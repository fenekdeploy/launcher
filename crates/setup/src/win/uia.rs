//! The window for Narrator and other screen readers: a UI Automation provider
//! over `ui::access`. The window answers `WM_GETOBJECT` with a root whose children are
//! the screen's nodes; pressing, toggling, choosing or focusing one posts a message
//! back to the window, which acts as a click or a key would. A node belongs to one
//! screen: once the screen changes, an old one says it is gone.
#![allow(unsafe_code)]
// UI Automation's own names, matched as they are.
#![allow(non_upper_case_globals)]

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4};
use windows::Win32::UI::Accessibility::{
    HeadingLevel1, IInvokeProvider, IInvokeProvider_Impl, IRangeValueProvider,
    IRangeValueProvider_Impl, IRawElementProviderFragment, IRawElementProviderFragment_Impl,
    IRawElementProviderFragmentRoot, IRawElementProviderFragmentRoot_Impl,
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, ISelectionItemProvider,
    ISelectionItemProvider_Impl, IToggleProvider, IToggleProvider_Impl, NavigateDirection,
    NavigateDirection_FirstChild, NavigateDirection_LastChild, NavigateDirection_NextSibling,
    NavigateDirection_Parent, NavigateDirection_PreviousSibling, Polite, ProviderOptions,
    ProviderOptions_ServerSideProvider, ProviderOptions_UseComThreading,
    StructureChangeType_ChildrenInvalidated, ToggleState, ToggleState_Off, ToggleState_On,
    UIA_AutomationFocusChangedEventId, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId,
    UIA_CheckBoxControlTypeId, UIA_ControlTypePropertyId, UIA_EditControlTypeId,
    UIA_HasKeyboardFocusPropertyId, UIA_HeadingLevelPropertyId, UIA_HyperlinkControlTypeId,
    UIA_InvokePatternId, UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId,
    UIA_IsEnabledPropertyId, UIA_IsKeyboardFocusablePropertyId, UIA_LiveRegionChangedEventId,
    UIA_LiveSettingPropertyId, UIA_NamePropertyId, UIA_PATTERN_ID, UIA_PROPERTY_ID,
    UIA_ProgressBarControlTypeId, UIA_RadioButtonControlTypeId, UIA_RangeValuePatternId,
    UIA_SelectionItemPatternId, UIA_TextControlTypeId, UIA_TogglePatternId, UiaAppendRuntimeId,
    UiaClientsAreListening, UiaDisconnectProvider, UiaHostProviderFromHwnd,
    UiaRaiseAutomationEvent, UiaRaiseStructureChangedEvent, UiaRect, UiaReturnRawElementProvider,
    UiaRootObjectId,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::core::{BOOL, Error, HRESULT, IUnknown, IUnknownImpl, Interface, Result, implement};

use crate::ui::Rect;
use crate::ui::access::{Node, Role};

/// Press the node (`wparam` its screen, `lparam` its place): as a click.
pub const WM_ACCESS_PRESS: u32 = WM_APP + 2;
/// Move the keyboard focus to the node.
pub const WM_ACCESS_FOCUS: u32 = WM_APP + 3;

/// UIA_E_ELEMENTNOTAVAILABLE: the node's screen is gone.
const GONE: HRESULT = HRESULT(0x8004_0201_u32 as i32);

#[derive(Default)]
struct Snapshot {
    /// Counts the screens: a node of another one is gone.
    screen: u32,
    nodes: Vec<Node>,
    /// The node with the keyboard focus.
    focus: Option<usize>,
    /// Device pixels per layout pixel.
    scale: f32,
}

struct Shared {
    hwnd: isize,
    snapshot: Mutex<Snapshot>,
    /// The window is gone: a reader still holding a node posts nothing anywhere.
    closed: AtomicBool,
}

impl Shared {
    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    fn with<T>(&self, f: impl FnOnce(&Snapshot) -> T) -> Option<T> {
        self.snapshot.lock().ok().map(|s| f(&s))
    }

    /// A layout rectangle on the screen, in device pixels.
    fn on_screen(&self, rect: Rect, scale: f32) -> UiaRect {
        let mut origin = POINT::default();
        // SAFETY: our own window; a point is written.
        let _ = unsafe { ClientToScreen(self.hwnd(), &mut origin) };
        UiaRect {
            left: f64::from(origin.x) + f64::from(rect.x * scale),
            top: f64::from(origin.y) + f64::from(rect.y * scale),
            width: f64::from(rect.w * scale),
            height: f64::from(rect.h * scale),
        }
    }

    fn post(&self, msg: u32, screen: u32, index: usize) -> Result<()> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(Error::from_hresult(GONE));
        }
        // SAFETY: a message to our own window; it checks both numbers.
        unsafe {
            PostMessageW(
                Some(self.hwnd()),
                msg,
                WPARAM(screen as usize),
                LPARAM(index as isize),
            )
        }
    }

    fn element(self: &Arc<Self>, screen: u32, index: usize) -> IRawElementProviderFragment {
        Element {
            shared: Arc::clone(self),
            screen,
            index,
        }
        .into()
    }

    fn root(self: &Arc<Self>) -> IRawElementProviderFragmentRoot {
        Root {
            shared: Arc::clone(self),
        }
        .into()
    }
}

/// The window's part: what it keeps between messages.
struct Host {
    shared: Arc<Shared>,
    /// Made when a reader first asks.
    root: Option<IRawElementProviderSimple>,
}

thread_local! {
    static HOST: RefCell<Option<Host>> = const { RefCell::new(None) };
}

/// Changes nothing: the root is made outside the window's own state.
pub fn get_object(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
    if lparam.0 as i32 != UiaRootObjectId {
        return None;
    }
    let root = HOST.with_borrow_mut(|host| {
        let host = host.get_or_insert_with(|| Host::new(hwnd));
        let shared = Arc::clone(&host.shared);
        host.root
            .get_or_insert_with(|| Root { shared }.into())
            .clone()
    });
    // SAFETY: the window's own message parameters, given back as they came. No part
    // of `HOST` is borrowed: Windows may ask again from inside.
    Some(unsafe { UiaReturnRawElementProvider(hwnd, wparam, lparam, &root) })
}

impl Host {
    fn new(hwnd: HWND) -> Self {
        Host {
            shared: Arc::new(Shared {
                hwnd: hwnd.0 as isize,
                snapshot: Mutex::new(Snapshot::default()),
                closed: AtomicBool::new(false),
            }),
            root: None,
        }
    }
}

/// The screen as it is now drawn; tells a listening reader what changed.
pub fn update(hwnd: HWND, nodes: Vec<Node>, focus_target: Option<usize>, scale: f32) {
    let (shared, asked) = HOST.with_borrow_mut(|host| {
        let host = host.get_or_insert_with(|| Host::new(hwnd));
        (Arc::clone(&host.shared), host.root.is_some())
    });
    let focus = focus_target.and_then(|t| nodes.iter().position(|n| n.target == Some(t)));
    let Ok(mut s) = shared.snapshot.lock() else {
        return;
    };
    // Another screen: other things to press, or another title. Words that count
    // down (time left, a share done) change in place.
    let same = |a: &Node, b: &Node| {
        a.role == b.role
            && a.target == b.target
            && a.action == b.action
            && a.heading == b.heading
            && (!a.heading || a.name == b.name)
    };
    let changed =
        s.nodes.len() != nodes.len() || s.nodes.iter().zip(&nodes).any(|(a, b)| !same(a, b));
    let moved = s.focus != focus;
    if changed {
        s.screen = s.screen.wrapping_add(1);
    }
    s.nodes = nodes;
    s.focus = focus;
    s.scale = scale;
    let screen = s.screen;
    let title = s.nodes.iter().position(|n| n.heading).filter(|_| changed);
    // Readers called from inside the events below read the snapshot themselves.
    drop(s);
    // SAFETY: asks only whether anyone listens.
    if !asked || !unsafe { UiaClientsAreListening() }.as_bool() {
        return;
    }
    let simple = |i: usize| {
        shared
            .element(screen, i)
            .cast::<IRawElementProviderSimple>()
    };
    // SAFETY: our own providers, alive through each call.
    unsafe {
        if changed {
            if let Ok(root) = shared.root().cast::<IRawElementProviderSimple>() {
                let mut id = [UiaAppendRuntimeId as i32];
                let _ = UiaRaiseStructureChangedEvent(
                    &root,
                    StructureChangeType_ChildrenInvalidated,
                    id.as_mut_ptr(),
                    1,
                );
            }
            // A new screen's title is read as it comes.
            if let Some(Ok(t)) = title.map(simple) {
                let _ = UiaRaiseAutomationEvent(&t, UIA_LiveRegionChangedEventId);
            }
        }
        if (moved || changed)
            && let Some(Ok(f)) = focus.map(simple)
        {
            let _ = UiaRaiseAutomationEvent(&f, UIA_AutomationFocusChangedEventId);
        }
    }
}

/// The window is going: readers let go of its nodes.
pub fn release(hwnd: HWND) {
    if let Some(host) = HOST.take() {
        host.shared.closed.store(true, Ordering::SeqCst);
        if let Ok(mut s) = host.shared.snapshot.lock() {
            s.nodes.clear();
            s.focus = None;
        }
        // SAFETY: tells Windows the window has no provider any more.
        unsafe {
            UiaReturnRawElementProvider(hwnd, WPARAM(0), LPARAM(0), None);
            if let Some(root) = host.root {
                let _ = UiaDisconnectProvider(&root);
            }
        }
    }
}

/// Whether the message came from a node of the screen now shown, and which one.
pub fn node_of(wparam: WPARAM, lparam: LPARAM) -> Option<Node> {
    let shared = HOST.with_borrow(|host| host.as_ref().map(|h| Arc::clone(&h.shared)))?;
    shared
        .with(|s| {
            (s.screen as usize == wparam.0)
                .then(|| s.nodes.get(lparam.0 as usize).cloned())
                .flatten()
        })
        .flatten()
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IRawElementProviderFragmentRoot
)]
struct Root {
    shared: Arc<Shared>,
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, _id: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }

    fn GetPropertyValue(&self, _id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        // The window's own name and type come from its host.
        Ok(VARIANT::default())
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // SAFETY: our own window.
        unsafe { UiaHostProviderFromHwnd(self.shared.hwnd()) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let (screen, n) = self
            .shared
            .with(|s| (s.screen, s.nodes.len()))
            .ok_or_else(Error::empty)?;
        let i = match direction {
            NavigateDirection_FirstChild if n > 0 => 0,
            NavigateDirection_LastChild if n > 0 => n - 1,
            _ => return Err(Error::empty()),
        };
        Ok(self.shared.element(screen, i))
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        Ok(UiaRect::default())
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.shared.root())
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let mut p = POINT {
            x: x as i32,
            y: y as i32,
        };
        // SAFETY: our own window; a point is converted.
        let _ = unsafe { ScreenToClient(self.shared.hwnd(), &mut p) };
        let hit = self
            .shared
            .with(|s| {
                let k = s.scale.max(0.1);
                let (x, y) = (p.x as f32 / k, p.y as f32 / k);
                // Something pressable before the text around it.
                let inside = |n: &&Node| n.rect.contains(x, y);
                let i = s
                    .nodes
                    .iter()
                    .filter(|n| n.target.is_some())
                    .find(inside)
                    .or_else(|| s.nodes.iter().find(inside))
                    .and_then(|n| s.nodes.iter().position(|m| m == n));
                i.map(|i| (s.screen, i))
            })
            .flatten();
        match hit {
            Some((screen, i)) => Ok(self.shared.element(screen, i)),
            None => Err(Error::empty()),
        }
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        match self
            .shared
            .with(|s| s.focus.map(|f| (s.screen, f)))
            .flatten()
        {
            Some((screen, i)) => Ok(self.shared.element(screen, i)),
            None => Err(Error::empty()),
        }
    }
}

#[implement(
    IRawElementProviderSimple,
    IRawElementProviderFragment,
    IInvokeProvider,
    IToggleProvider,
    ISelectionItemProvider,
    IRangeValueProvider
)]
struct Element {
    shared: Arc<Shared>,
    screen: u32,
    index: usize,
}

impl Element {
    /// The node, while its screen is shown; and whether it has the focus.
    fn node(&self) -> Result<(Node, bool, f32)> {
        self.shared
            .with(|s| {
                (s.screen == self.screen)
                    .then(|| s.nodes.get(self.index).cloned())
                    .flatten()
                    .map(|n| (n, s.focus == Some(self.index), s.scale))
            })
            .flatten()
            .ok_or_else(|| Error::from_hresult(GONE))
    }

    fn press(&self) -> Result<()> {
        let (node, _, _) = self.node()?;
        if node.action.is_none() {
            return Err(Error::from_hresult(GONE));
        }
        self.shared.post(WM_ACCESS_PRESS, self.screen, self.index)
    }
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }

    fn GetPatternProvider(&self, id: UIA_PATTERN_ID) -> Result<IUnknown> {
        let (node, _, _) = self.node()?;
        let pattern: Option<IUnknown> = match node.role {
            Role::Button | Role::Link if id == UIA_InvokePatternId => {
                Some(self.to_interface::<IInvokeProvider>().into())
            }
            Role::CheckBox if id == UIA_TogglePatternId => {
                Some(self.to_interface::<IToggleProvider>().into())
            }
            Role::RadioButton if id == UIA_SelectionItemPatternId => {
                Some(self.to_interface::<ISelectionItemProvider>().into())
            }
            Role::ProgressBar if id == UIA_RangeValuePatternId => {
                Some(self.to_interface::<IRangeValueProvider>().into())
            }
            _ => None,
        };
        pattern.ok_or_else(Error::empty)
    }

    fn GetPropertyValue(&self, id: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let (node, focused, _) = self.node()?;
        let pressable = node.target.is_some();
        Ok(match id {
            UIA_ControlTypePropertyId => VARIANT::from(
                match node.role {
                    Role::Button => UIA_ButtonControlTypeId,
                    Role::Link => UIA_HyperlinkControlTypeId,
                    Role::CheckBox => UIA_CheckBoxControlTypeId,
                    Role::RadioButton => UIA_RadioButtonControlTypeId,
                    Role::Text => UIA_TextControlTypeId,
                    Role::ProgressBar => UIA_ProgressBarControlTypeId,
                    Role::Edit => UIA_EditControlTypeId,
                }
                .0,
            ),
            UIA_NamePropertyId => VARIANT::from(node.name.as_str()),
            UIA_AutomationIdPropertyId => match node.action {
                Some(a) => VARIANT::from(format!("{a:?}").as_str()),
                None => VARIANT::default(),
            },
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(pressable),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(focused),
            UIA_IsEnabledPropertyId
            | UIA_IsControlElementPropertyId
            | UIA_IsContentElementPropertyId => VARIANT::from(true),
            // The screen's first text, its title, is read when the screen changes.
            // The screen's title is read when the screen changes.
            UIA_LiveSettingPropertyId if node.heading => VARIANT::from(Polite.0),
            UIA_HeadingLevelPropertyId if node.heading => VARIANT::from(HeadingLevel1.0),
            _ => VARIANT::default(),
        })
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let n = self
            .shared
            .with(|s| (s.screen == self.screen).then_some(s.nodes.len()))
            .flatten()
            .ok_or_else(|| Error::from_hresult(GONE))?;
        match direction {
            NavigateDirection_Parent => Ok(self.shared.root().cast()?),
            NavigateDirection_NextSibling if self.index + 1 < n => {
                Ok(self.shared.element(self.screen, self.index + 1))
            }
            NavigateDirection_PreviousSibling if self.index > 0 => {
                Ok(self.shared.element(self.screen, self.index - 1))
            }
            _ => Err(Error::empty()),
        }
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        let id = [
            UiaAppendRuntimeId as i32,
            (self.screen & 0x7fff_ffff) as i32,
            self.index as i32,
        ];
        // SAFETY: a new array of three numbers; Windows frees it.
        unsafe {
            let array = SafeArrayCreateVector(VT_I4, 0, id.len() as u32);
            if array.is_null() {
                return Err(Error::from_hresult(GONE));
            }
            for (i, v) in id.iter().enumerate() {
                SafeArrayPutElement(array, &(i as i32), std::ptr::from_ref(v).cast())?;
            }
            Ok(array)
        }
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let (node, _, scale) = self.node()?;
        Ok(self.shared.on_screen(node.rect, scale))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        let (node, _, _) = self.node()?;
        if node.target.is_none() {
            return Ok(());
        }
        self.shared.post(WM_ACCESS_FOCUS, self.screen, self.index)
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(self.shared.root())
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.press()
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.press()
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        let (node, _, _) = self.node()?;
        Ok(if node.on == Some(true) {
            ToggleState_On
        } else {
            ToggleState_Off
        })
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.press()
    }

    fn AddToSelection(&self) -> Result<()> {
        self.press()
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Err(Error::from_hresult(GONE))
    }

    fn IsSelected(&self) -> Result<BOOL> {
        let (node, _, _) = self.node()?;
        Ok(BOOL::from(node.on == Some(true)))
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Err(Error::empty())
    }
}

impl IRangeValueProvider_Impl for Element_Impl {
    fn SetValue(&self, _val: f64) -> Result<()> {
        Err(Error::from_hresult(GONE))
    }

    fn Value(&self) -> Result<f64> {
        let (node, _, _) = self.node()?;
        Ok(node
            .value
            .map_or(0.0, |v| f64::from(v.clamp(0.0, 1.0)) * 100.0))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        Ok(true.into())
    }

    fn Maximum(&self) -> Result<f64> {
        Ok(100.0)
    }

    fn Minimum(&self) -> Result<f64> {
        Ok(0.0)
    }

    fn LargeChange(&self) -> Result<f64> {
        Ok(10.0)
    }

    fn SmallChange(&self) -> Result<f64> {
        Ok(1.0)
    }
}
