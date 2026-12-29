//! Menus that a program draws in a window of its own (Qt's, Windows Forms'),
//! read and chosen from the way screen readers do it (UI Automation).
//!
//! Only windows of the icon's own program are asked. A browser engine, which
//! shows its menus from another one, would keep its whole accessibility
//! running from then on, and slow down for it.
use super::{CLOSES_WITHIN, LOOK, Row, class_of};
use std::{thread::sleep, time::Duration, time::Instant};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, RECT, WPARAM},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::{
            Accessibility::{
                CUIAutomation8, ExpandCollapseState_LeafNode, IUIAutomation2, IUIAutomationElement,
                IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern,
                IUIAutomationLegacyIAccessiblePattern, IUIAutomationTogglePattern, ToggleState_On,
                TreeScope_Subtree, UIA_CONTROLTYPE_ID, UIA_ControlTypePropertyId,
                UIA_ExpandCollapsePatternId, UIA_InvokePatternId, UIA_LegacyIAccessiblePatternId,
                UIA_MenuItemControlTypeId, UIA_SeparatorControlTypeId, UIA_TogglePatternId,
            },
            WindowsAndMessaging::*,
        },
    },
    core::BOOL,
};

/// How long the program may take to answer one question.
const ANSWERS_WITHIN_MS: u32 = 600;
/// A choice can open a dialog, and then only comes back once that is closed.
const CHOSEN_WITHIN: Duration = Duration::from_millis(150);
const MOST_ROWS: i32 = 60;
const STATE_CHECKED: u32 = 0x10;
const STATE_HAS_POPUP: u32 = 0x4000_0000;

/// COM, for as long as a thread of ours needs it.
pub(super) struct Com(bool);

impl Com {
    pub(super) fn start() -> Self {
        // SAFETY: Paired with the one below, on the same thread.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Paired with the one above.
            unsafe { CoUninitialize() };
        }
    }
}

/// A menu's window, taken off every display.
pub(super) struct Drawn {
    pub(super) window: HWND,
    at: RECT,
}

/// Whether it could be a menu: no title bar, nothing to resize it by, and no
/// page of a browser engine in it.
fn is_like_a_menu(window: HWND) -> bool {
    // SAFETY: A read-only question.
    let style = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32;
    style & WS_POPUP.0 != 0 && style & (WS_CAPTION.0 | WS_THICKFRAME.0) == 0 && !is_browser(window)
}

fn is_browser(window: HWND) -> bool {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        let is = is_engine(&class_of(window));
        if is {
            // SAFETY: `found` is the one below, for as long as this runs.
            unsafe { *(found.0 as *mut bool) = true };
        }
        (!is).into()
    }
    let mut found = is_engine(&class_of(window));
    if !found {
        // SAFETY: The answer outlives the call.
        let _ =
            unsafe { EnumChildWindows(Some(window), Some(each), LPARAM(&raw mut found as isize)) };
    }
    found
}

fn is_engine(class: &str) -> bool {
    ["Chrome_", "Cef", "Mozilla"]
        .iter()
        .any(|name| class.starts_with(name))
}

impl Drawn {
    pub(super) fn catch(window: HWND) -> Option<Self> {
        if !is_like_a_menu(window) {
            return None;
        }
        let mut at = RECT::default();
        // SAFETY: A valid output.
        unsafe { GetWindowRect(window, &mut at) }.ok()?;
        let caught = Self { window, at };
        caught.put(-32_000, -32_000);
        Some(caught)
    }

    fn put(&self, x: i32, y: i32) {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        // SAFETY: The place of another program's window; Windows checks both.
        let _ = unsafe { SetWindowPos(self.window, None, x, y, 0, 0, flags) };
    }

    pub(super) fn reveal(&self) {
        self.put(self.at.left, self.at.top);
    }

    pub(super) fn is_open(&self) -> bool {
        // SAFETY: Read-only.
        unsafe { IsWindowVisible(self.window) }.as_bool()
    }

    /// Whether it did close.
    pub(super) fn close(&self) -> bool {
        escape(self.window);
        let started = Instant::now();
        while self.is_open() {
            if started.elapsed() > CLOSES_WITHIN {
                return false;
            }
            sleep(LOOK);
        }
        true
    }

    /// Its rows, or `None` if this is no menu, or one with submenus: those
    /// have no rows before they are open.
    pub(super) fn read(&self) -> Option<Vec<Row>> {
        let rows: Vec<Row> = elements(self.window)?
            .iter()
            .map(|(kind, element)| row(*kind, element))
            .collect::<Option<_>>()?;
        rows.iter()
            .any(|row| matches!(row, Row::Choice { .. }))
            .then_some(rows)
    }

    /// Chooses the row at `wanted`, or the only one called `text`. `None` if
    /// this is no menu after all.
    pub(super) fn choose(&self, wanted: usize, text: &str) -> Option<bool> {
        let rows = self.read()?;
        let elements = elements(self.window)?;
        let row = super::place(&rows, wanted, text).and_then(|place| elements.get(place));
        let Some((_, row)) = row else {
            self.close();
            return Some(false);
        };
        // Some leave the menu up, others only close it after a dialog.
        let window = self.window.0 as isize;
        let _ = std::thread::Builder::new()
            .name("muelle-tray-close".into())
            .spawn(move || {
                sleep(CHOSEN_WITHIN);
                let window = HWND(window as *mut _);
                // SAFETY: A read-only question.
                if unsafe { IsWindowVisible(window) }.as_bool() {
                    escape(window);
                }
            });
        // An error here says little: a program that is asked to quit is gone
        // before it answers.
        // SAFETY: Calls on live objects of this thread.
        unsafe {
            if let Ok(row) =
                row.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
            {
                let _ = row.Invoke();
            } else if let Ok(row) = row
                .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                    UIA_LegacyIAccessiblePatternId,
                )
            {
                let _ = row.DoDefaultAction();
            } else {
                return Some(false);
            }
        }
        Some(true)
    }
}

fn escape(window: HWND) {
    const SCAN: isize = 0x01;
    // SAFETY: A key as from the keyboard, to the window of a menu.
    unsafe {
        let key = WPARAM(usize::from(
            windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE.0,
        ));
        let _ = PostMessageW(Some(window), WM_KEYDOWN, key, LPARAM(SCAN << 16 | 1));
        let _ = PostMessageW(
            Some(window),
            WM_KEYUP,
            key,
            LPARAM(0xC000_0001 | SCAN << 16),
        );
    }
}

/// The rows of a menu in their order, with what they are.
fn elements(window: HWND) -> Option<Vec<(UIA_CONTROLTYPE_ID, IUIAutomationElement)>> {
    // SAFETY: Calls on objects of this thread, with valid values.
    unsafe {
        let automation: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        automation.SetConnectionTimeout(ANSWERS_WITHIN_MS).ok()?;
        automation.SetTransactionTimeout(ANSWERS_WITHIN_MS).ok()?;
        let is = |kind: UIA_CONTROLTYPE_ID| {
            automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind.0.into())
        };
        let rows = automation
            .CreateOrCondition(
                &is(UIA_MenuItemControlTypeId).ok()?,
                &is(UIA_SeparatorControlTypeId).ok()?,
            )
            .ok()?;
        let found = automation
            .ElementFromHandle(window)
            .ok()?
            .FindAll(TreeScope_Subtree, &rows)
            .ok()?;
        let count = found.Length().ok()?;
        if !(1..=MOST_ROWS).contains(&count) {
            return None;
        }
        (0..count)
            .map(|index| {
                let element = found.GetElement(index).ok()?;
                Some((element.CurrentControlType().ok()?, element))
            })
            .collect()
    }
}

fn row(kind: UIA_CONTROLTYPE_ID, element: &IUIAutomationElement) -> Option<Row> {
    if kind == UIA_SeparatorControlTypeId {
        return Some(Row::Divider);
    }
    // SAFETY: Read-only questions to a live object.
    unsafe {
        let name = element.CurrentName().ok()?.to_string();
        if name.trim().is_empty() {
            return None;
        }
        let state = element
            .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            )
            .and_then(|row| row.CurrentState())
            .unwrap_or(0);
        let opens = element
            .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId)
            .and_then(|row| row.CurrentExpandCollapseState())
            .is_ok_and(|state| state != ExpandCollapseState_LeafNode);
        if opens || state & STATE_HAS_POPUP != 0 {
            return None;
        }
        let on = element
            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .and_then(|row| row.CurrentToggleState())
            .is_ok_and(|state| state == ToggleState_On);
        Some(Row::Choice {
            // Said as it is shown: an "&" here is one.
            text: name.replace('&', "&&"),
            ticked: on || state & STATE_CHECKED != 0,
            enabled: element.CurrentIsEnabled().ok()?.as_bool(),
        })
    }
}
