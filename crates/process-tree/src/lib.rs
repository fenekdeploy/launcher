//! Ends what a child process started when the child ends, on Windows.
//!
//! Windows has no process groups. A job object does the same thing: [`Job::holding`]
//! puts a child in a new job that ends every process in it when its last handle
//! closes (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), and a process the child starts joins
//! the job too. Dropping the [`Job`] ends them all, whether the child has exited or
//! not, and so does the caller's own end, since Windows closes its handles then. The
//! launcher's core forbids unsafe code; this crate holds the Windows calls. Elsewhere a
//! [`Job`] holds nothing.

use std::process::Child;

/// A job that holds a child and what it starts. Dropping it ends them.
pub struct Job(imp::Handle);

impl Job {
    /// Puts `child` in a new job. An error leaves the child as it was, outside any
    /// job of ours.
    pub fn holding(child: &Child) -> std::io::Result<Self> {
        imp::holding(child).map(Job)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        imp::end(&self.0);
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::io::AsRawHandle as _;
    use std::process::Child;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows::core::PCWSTR;

    /// The job's handle, owned: closed once, on drop.
    pub struct Handle(HANDLE);

    // SAFETY: a job handle is a kernel handle, usable from any thread.
    #[allow(unsafe_code)]
    unsafe impl Send for Handle {}

    fn io(error: windows::core::Error) -> std::io::Error {
        std::io::Error::from_raw_os_error(error.code().0)
    }

    #[allow(unsafe_code)]
    pub fn holding(child: &Child) -> std::io::Result<Handle> {
        // SAFETY: no attributes and no name: a new, unnamed job.
        let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(io)?;
        let job = Handle(job);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = u32::try_from(std::mem::size_of_val(&limits))
            .map_err(|_| std::io::Error::other("limits"))?;
        // SAFETY: `limits` is the structure this information class names, of `size`
        // bytes, alive for the call.
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(&limits).cast(),
                size,
            )
        }
        .map_err(io)?;
        let process = HANDLE(child.as_raw_handle());
        // SAFETY: `process` is the child's own handle, open while `child` lives; the
        // call only reads it.
        unsafe { AssignProcessToJobObject(job.0, process) }.map_err(io)?;
        Ok(job)
    }

    #[allow(unsafe_code)]
    pub fn end(job: &Handle) {
        // SAFETY: `job.0` is the job's handle, open until the handle is dropped.
        let _ = unsafe { TerminateJobObject(job.0, 1) };
    }

    /// Closes the job; for a job that holds the child, that also ends what is in it.
    impl Drop for Handle {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            // SAFETY: the handle's only close: `Handle` owns it and is dropped once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::process::Child;

    pub struct Handle;

    pub fn holding(_child: &Child) -> std::io::Result<Handle> {
        Ok(Handle)
    }

    pub fn end(_job: &Handle) {}
}
