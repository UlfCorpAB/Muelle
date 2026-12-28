//! Windows' Night light. There is no public way to switch it: Settings keeps
//! it in one registry value, and Windows follows that value as it changes.
//! Only a value in the form known here is ever written.
use std::time::{SystemTime, UNIX_EPOCH};
use windows::{
    Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_BINARY, RRF_RT_REG_BINARY, RegGetValueW, RegSetKeyValueW,
    },
    core::{PCWSTR, w},
};

const PLACE: PCWSTR = w!(
    "Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate"
);

/// How the value begins, up to when it was written.
const HEAD: [u8; 10] = [0x43, 0x42, 1, 0, 0x0A, 2, 1, 0, 0x2A, 6];
/// Between that and how long the state is.
const MIDDLE: [u8; 3] = [0x2A, 0x2B, 0x0E];
/// How the state begins; "on" comes right after it, and is absent when off.
const STATE: [u8; 4] = [0x43, 0x42, 1, 0];
const ON: [u8; 2] = [0x10, 0];
/// Somebody has switched it by hand.
const BY_HAND: [u8; 3] = [0xD0, 0x0A, 2];

/// The value, taken apart.
struct Value<'a> {
    written: u64,
    /// What follows `STATE` and `ON`.
    rest: &'a [u8],
    on: bool,
    tail: &'a [u8],
}

/// Seven bits a byte, the lowest first.
fn number(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..63).step_by(7) {
        let (first, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(first & 0x7F) << shift;
        if first & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn put_number(out: &mut Vec<u8>, mut value: u64) {
    while value > 0x7F {
        out.push((value & 0x7F) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn parse(bytes: &[u8]) -> Option<Value<'_>> {
    let mut bytes = bytes.strip_prefix(&HEAD)?;
    let written = number(&mut bytes)?;
    let mut bytes = bytes.strip_prefix(&MIDDLE)?;
    let length = usize::try_from(number(&mut bytes)?).ok()?;
    let (state, tail) = bytes.split_at_checked(length)?;
    let state = state.strip_prefix(&STATE)?;
    let on = state.strip_prefix(&ON);
    Some(Value {
        written,
        rest: on.unwrap_or(state),
        on: on.is_some(),
        tail,
    })
}

/// The value with Night light on or off, written at `now` (seconds since
/// 1970), or nothing if it is not in the form known here.
fn with_state(bytes: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
    let value = parse(bytes)?;
    let mut state = STATE.to_vec();
    if on {
        state.extend(ON);
    }
    if !value.rest.starts_with(&BY_HAND) {
        state.extend(BY_HAND);
    }
    state.extend(value.rest);
    let mut out = HEAD.to_vec();
    // Windows takes the later one of two.
    put_number(&mut out, now.max(value.written + 1));
    out.extend(MIDDLE);
    put_number(&mut out, state.len() as u64);
    out.extend(state);
    out.extend(value.tail);
    Some(out)
}

fn read() -> Option<Vec<u8>> {
    let mut data = vec![0u8; 512];
    let mut size = data.len() as u32;
    // SAFETY: The buffer and its size live through the call.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PLACE,
            w!("Data"),
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    }
    .ok()
    .ok()?;
    data.truncate(size as usize);
    Some(data)
}

/// Whether it is on, if Windows tells in a form known here.
#[must_use]
pub fn is_on() -> Option<bool> {
    parse(&read()?).map(|value| value.on)
}

/// Switches it; `false` if that has to be done in Windows' own settings.
pub fn set(on: bool) -> bool {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |now| now.as_secs());
    let Some(data) = read().and_then(|old| with_state(&old, on, now)) else {
        return false;
    };
    // SAFETY: The bytes live through the call.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            PLACE,
            w!("Data"),
            REG_BINARY.0,
            Some(data.as_ptr().cast()),
            data.len() as u32,
        )
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PC where nobody had ever touched it.
    const NEVER: [u8; 38] = [
        0x43, 0x42, 1, 0, 0x0A, 2, 1, 0, 0x2A, 6, 0xE0, 0xF5, 0xC7, 0xD9, 6, 0x2A, 0x2B, 0x0E,
        0x10, 0x43, 0x42, 1, 0, 0xC6, 0x14, 0xE1, 0xE7, 0xED, 0xE1, 0x8A, 0xD2, 0xE5, 0xEE, 1, 0,
        0, 0, 0,
    ];
    /// As Windows itself writes it when switched on.
    const SWITCHED_ON: [u8; 43] = [
        0x43, 0x42, 1, 0, 0x0A, 2, 1, 0, 0x2A, 6, 0xDD, 0xF8, 0xD6, 0xFA, 5, 0x2A, 0x2B, 0x0E,
        0x15, 0x43, 0x42, 1, 0, 0x10, 0, 0xD0, 0x0A, 2, 0xC6, 0x14, 0x88, 0xF0, 0x91, 0xFC, 0xB1,
        0xCF, 0xA6, 0xEB, 1, 0, 0, 0, 0,
    ];

    #[test]
    fn it_should_switch_on_and_off_and_nothing_else() {
        let now = 1_798_500_000;
        assert!(parse(&NEVER).is_some_and(|value| !value.on && value.tail == [0; 3]));
        assert!(parse(&SWITCHED_ON).is_some_and(|value| value.on));

        let off = with_state(&SWITCHED_ON, false, now).unwrap_or_default();
        assert_eq!(off.len(), SWITCHED_ON.len() - 2);
        assert_eq!(off[18], 0x13, "the length Windows writes when off");
        assert_eq!(off[23..], SWITCHED_ON[25..], "the rest as it was");
        assert!(parse(&off).is_some_and(|value| !value.on && value.written == now));
        let on = with_state(&off, true, now + 5).unwrap_or_default();
        assert_eq!(on[18..], SWITCHED_ON[18..], "and back as Windows had it");

        let first = with_state(&NEVER, true, now).unwrap_or_default();
        assert_eq!(first[18], 0x15);
        assert_eq!(first[23..28], [0x10, 0, 0xD0, 0x0A, 2]);
        assert_eq!(first[28..], NEVER[23..]);
    }

    #[test]
    fn it_should_be_newer_than_what_it_replaces() {
        let written = |bytes: &[u8]| parse(bytes).map_or(0, |value| value.written);
        let before = written(&NEVER);
        assert!(before > 1_700_000_000, "seconds since 1970: {before}");
        let after = with_state(&NEVER, true, 5).unwrap_or_default();
        assert_eq!(written(&after), before + 1, "a clock set back");
    }

    #[test]
    fn anything_else_should_be_left_alone() {
        for length in 0..NEVER.len() - 4 {
            assert!(with_state(&NEVER[..length], true, 1).is_none(), "{length}");
        }
        for at in (0..10).chain(15..23) {
            let mut other = NEVER;
            other[at] ^= 0x44;
            assert!(with_state(&other, true, 1).is_none(), "byte {at}");
        }
        assert!(with_state(&[0xFF; 64], true, 1).is_none());
    }
}
