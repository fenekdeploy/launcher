//! Ends what a child process started when the child ends, on Windows.
//!
//! Windows has no process groups. A job object does the same thing: [`Job::start`]
//! starts a child in a new job that ends every process in it when its last handle
//! closes (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`), and a process the child starts joins
//! the job too. The child starts suspended and runs only once it is in the job, so
//! nothing it starts can be made before the job holds it. Dropping the [`Job`] ends them all, whether the child has exited or
//! not, and so does the caller's own end, since Windows closes its handles then. The
//! launcher's core forbids unsafe code; this crate holds the Windows calls. Elsewhere a
//! [`Job`] holds nothing.

use std::process::{Child, Command};

/// A job that holds a child and what it starts. Dropping it ends them.
pub struct Job(imp::Handle);

impl Job {
    /// Starts `command` in a new job, with the process creation `flags` given (on
    /// Windows they replace the command's own). On an error after the start the
    /// child is ended, never left running outside the job.
    pub fn start(command: &mut Command, flags: u32) -> std::io::Result<(Child, Self)> {
        imp::start(command, flags).map(|(child, handle)| (child, Job(handle)))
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
    use std::os::windows::process::CommandExt as _;
    use std::process::{Child, Command};

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows::Win32::System::Threading::{
        CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    };
    use windows::core::PCWSTR;

    /// A handle, owned: closed once, on drop.
    pub struct Handle(HANDLE);

    // SAFETY: a job handle is a kernel handle, usable from any thread.
    #[allow(unsafe_code)]
    unsafe impl Send for Handle {}

    fn io(error: windows::core::Error) -> std::io::Error {
        std::io::Error::from_raw_os_error(error.code().0)
    }

    pub fn start(command: &mut Command, flags: u32) -> std::io::Result<(Child, Handle)> {
        command.creation_flags(flags | CREATE_NO_WINDOW.0 | CREATE_SUSPENDED.0);
        let mut child = command.spawn()?;
        match hold(&child) {
            Ok(job) => Ok((child, job)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        }
    }

    /// Puts the suspended `child` in a new job, then lets it run.
    #[allow(unsafe_code)]
    fn hold(child: &Child) -> std::io::Result<Handle> {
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
        resume(child.id())?;
        Ok(job)
    }

    /// Resumes the threads of the process `pid`: a process started suspended has
    /// one, its first.
    #[allow(unsafe_code)]
    fn resume(pid: u32) -> std::io::Result<()> {
        // SAFETY: a snapshot of every thread; the call takes no pointer.
        let snapshot =
            Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }.map_err(io)?);
        let mut entry = THREADENTRY32 {
            dwSize: u32::try_from(std::mem::size_of::<THREADENTRY32>())
                .map_err(|_| std::io::Error::other("entry"))?,
            ..THREADENTRY32::default()
        };
        let mut resumed = 0;
        // SAFETY: `entry` is a THREADENTRY32 with its size set, alive for the call.
        let mut next = unsafe { Thread32First(snapshot.0, &raw mut entry) };
        while next.is_ok() {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: opens a thread by its id; the call takes no pointer.
                let thread = Handle(
                    unsafe { OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID) }
                        .map_err(io)?,
                );
                // SAFETY: `thread` is open with the right to resume it.
                if unsafe { ResumeThread(thread.0) } == u32::MAX {
                    return Err(std::io::Error::last_os_error());
                }
                resumed += 1;
            }
            // SAFETY: as for the first entry.
            next = unsafe { Thread32Next(snapshot.0, &raw mut entry) };
        }
        if resumed == 0 {
            return Err(std::io::Error::other("the started process has no thread"));
        }
        Ok(())
    }

    #[allow(unsafe_code)]
    pub fn end(job: &Handle) {
        // SAFETY: `job.0` is the job's handle, open until the handle is dropped.
        let _ = unsafe { TerminateJobObject(job.0, 1) };
    }

    /// Closes the handle; for a job that holds the child, that also ends what is in it.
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
    use std::process::{Child, Command};

    pub struct Handle;

    pub fn start(command: &mut Command, _flags: u32) -> std::io::Result<(Child, Handle)> {
        command.spawn().map(|child| (child, Handle))
    }

    pub fn end(_job: &Handle) {}
}
