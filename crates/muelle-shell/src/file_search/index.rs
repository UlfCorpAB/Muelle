//! The connection to Windows' index: questions in its SQL, rows as answers.
use super::{Question, ranking::DOCUMENTS};
use std::mem::{offset_of, size_of};
use windows::{
    Win32::{
        Foundation::{E_POINTER, FILETIME},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Search::{
                DBACCESSOR_ROWDATA, DBBINDING, DBMEMOWNER_CLIENTOWNED, DBPARAMIO_NOTPARAM,
                DBPART_STATUS, DBPART_VALUE, DBSTATUS_S_OK, DBSTATUS_S_TRUNCATED, DBTYPE_FILETIME,
                DBTYPE_WSTR, HACCESSOR, IAccessor, ICommandText, IDBCreateCommand,
                IDBCreateSession, IDBInitialize, IDataInitialize, IRowset, MSDAINITIALIZE,
            },
        },
    },
    core::{Error, GUID, HSTRING, IUnknown, Interface, Result, w},
};

/// The usual language of questions, which here is the index's SQL.
const USUAL: GUID = GUID::from_u128(0xc8b521fb_5cf3_11ce_ade5_00aa0044773d);
/// Rows fetched in one go.
const ROWS: usize = 64;
const ADDRESS: usize = 1100;
/// Windows' summary of a file is no longer than 1024.
const WORDS: usize = 1100;

/// A line of an answer.
#[derive(Clone, Debug, Default)]
pub struct Row {
    /// `file:C:/…`
    pub address: String,
    /// In seconds since 1970.
    pub changed: u64,
    /// The beginning of what is in it, where that was asked for.
    pub words: String,
}

pub struct Index {
    session: IDBCreateCommand,
}

/// Where the values of a row are written.
#[repr(C)]
struct Raw {
    changed: FILETIME,
    changed_is: u32,
    address_is: u32,
    words_is: u32,
    address: [u16; ADDRESS],
    words: [u16; WORDS],
}

impl Index {
    pub fn open() -> Result<Self> {
        // SAFETY: COM is on for this thread; each interface is asked for by
        // its own id and dropped by itself.
        unsafe {
            let links: IDataInitialize =
                CoCreateInstance(&MSDAINITIALIZE, None, CLSCTX_INPROC_SERVER)?;
            let mut source: Option<IUnknown> = None;
            links.GetDataSource(
                None,
                CLSCTX_INPROC_SERVER.0,
                w!("provider=Search.CollatorDSO.1;EXTENDED PROPERTIES=\"Application=Windows\""),
                &IDBInitialize::IID,
                &raw mut source,
            )?;
            let source: IDBInitialize = source.ok_or(Error::from(E_POINTER))?.cast()?;
            source.Initialize()?;
            let sessions: IDBCreateSession = source.cast()?;
            let session = sessions.CreateSession(None, &IDBCreateCommand::IID)?;
            Ok(Self {
                session: session.cast()?,
            })
        }
    }

    /// The rows for `words`, the newest first; fewer if told to `stop`.
    pub fn ask(
        &self,
        question: Question,
        words: &[String],
        stop: &dyn Fn() -> bool,
    ) -> Result<Vec<Row>> {
        let text = HSTRING::from(sql(question, words));
        // SAFETY: As above; the buffers live through the calls that fill them.
        unsafe {
            let command = self.session.CreateCommand(None, &ICommandText::IID)?;
            let command: ICommandText = command.cast()?;
            command.SetCommandText(&USUAL, &text)?;
            let mut rows: Option<IUnknown> = None;
            command.Execute(None, &IRowset::IID, None, None, Some(&raw mut rows))?;
            // Nothing at all may come without rows.
            let Some(rows) = rows else {
                return Ok(Vec::new());
            };
            read(&rows.cast()?, question == Question::Inside, stop)
        }
    }
}

/// `words` have only letters and digits in them.
fn sql(question: Question, words: &[String]) -> String {
    let all: Vec<String> = words.iter().map(|word| format!("\"{word}*\"")).collect();
    let all = all.join(" AND ");
    let named = format!("CONTAINS(System.FileName, '{all}')");
    let documents = || {
        let kinds = DOCUMENTS
            .iter()
            .map(|kind| format!("System.ItemType='.{kind}'"));
        format!("({})", kinds.collect::<Vec<_>>().join(" OR "))
    };
    let (most, more, which) = match question {
        // Many of them may be in programs' folders, which leaving out in the
        // question takes seconds.
        Question::Documents => (500, "", format!("{named} AND {}", documents())),
        Question::Folders => (120, "", format!("{named} AND System.ItemType='Directory'")),
        Question::Inside => (
            120,
            ", System.Search.AutoSummary",
            format!(
                "CONTAINS(System.Search.Contents, '{all}') AND {}",
                documents()
            ),
        ),
        Question::Names => (
            200,
            "",
            format!(
                "{named} AND System.ItemType<>'Directory' AND System.ItemType<>'.lnk' \
                 AND System.ItemType<>'.url'"
            ),
        ),
    };
    format!(
        "SELECT TOP {most} System.ItemUrl, System.DateModified{more} FROM SystemIndex \
         WHERE SCOPE='file:' AND {which} ORDER BY System.DateModified DESC"
    )
}

/// # Safety
/// `rows` have an address, a date and, if `with_words`, a text.
unsafe fn read(rows: &IRowset, with_words: bool, stop: &dyn Fn() -> bool) -> Result<Vec<Row>> {
    let bind = |ordinal, value, status, size, kind| DBBINDING {
        iOrdinal: ordinal,
        obValue: value,
        obStatus: status,
        dwPart: (DBPART_VALUE.0 | DBPART_STATUS.0) as u32,
        dwMemOwner: DBMEMOWNER_CLIENTOWNED.0 as u32,
        eParamIO: DBPARAMIO_NOTPARAM.0 as u32,
        cbMaxLen: size,
        wType: kind,
        ..Default::default()
    };
    let text = DBTYPE_WSTR.0 as u16;
    let bindings = [
        bind(
            1,
            offset_of!(Raw, address),
            offset_of!(Raw, address_is),
            ADDRESS * 2,
            text,
        ),
        bind(
            2,
            offset_of!(Raw, changed),
            offset_of!(Raw, changed_is),
            size_of::<FILETIME>(),
            DBTYPE_FILETIME.0 as u16,
        ),
        bind(
            3,
            offset_of!(Raw, words),
            offset_of!(Raw, words_is),
            WORDS * 2,
            text,
        ),
    ];
    let count = if with_words { 3 } else { 2 };
    let accessor: IAccessor = rows.cast()?;
    let mut handle = HACCESSOR::default();
    // SAFETY: The bindings lie within `Raw`, whose size is told.
    unsafe {
        accessor.CreateAccessor(
            DBACCESSOR_ROWDATA.0 as u32,
            count,
            bindings.as_ptr(),
            size_of::<Raw>(),
            &raw mut handle,
            None,
        )?;
    }
    // SAFETY: The handle is the one just made.
    let read = unsafe { fetch(rows, handle, stop) };
    // SAFETY: As above; nothing uses it any more.
    let _ = unsafe { accessor.ReleaseAccessor(handle, None) };
    read
}

/// # Safety
/// `accessor` writes a `Raw`.
unsafe fn fetch(rows: &IRowset, accessor: HACCESSOR, stop: &dyn Fn() -> bool) -> Result<Vec<Row>> {
    let mut found = Vec::new();
    // Too large for a small stack.
    let mut raw = Box::new(Raw {
        changed: FILETIME::default(),
        changed_is: 0,
        address_is: 0,
        words_is: 0,
        address: [0; ADDRESS],
        words: [0; WORDS],
    });
    while !stop() {
        let mut handles = [0usize; ROWS];
        // The call wants the place of a pointer to the handles; how many it
        // may write is told by the length of this.
        let mut places = [std::ptr::null_mut(); ROWS];
        places[0] = handles.as_mut_ptr();
        let mut count = 0;
        // SAFETY: There is room for as many handles as are asked for; the
        // rows are let go below.
        unsafe { rows.GetNextRows(0, 0, &raw mut count, &mut places)? };
        let count = count.min(ROWS);
        for row in &handles[..count] {
            raw.words_is = u32::MAX;
            // SAFETY: The accessor writes within `Raw`.
            if unsafe { rows.GetData(*row, accessor, (&raw mut *raw).cast()) }.is_ok() {
                found.push(row_of(&raw));
            }
        }
        if count == 0 {
            break;
        }
        let nothing = std::ptr::null_mut();
        // SAFETY: These are the rows just fetched.
        unsafe { rows.ReleaseRows(count, handles.as_ptr(), std::ptr::null(), nothing, nothing)? };
    }
    Ok(found)
}

fn row_of(raw: &Raw) -> Row {
    let is_there =
        |status: u32| status == DBSTATUS_S_OK.0 as u32 || status == DBSTATUS_S_TRUNCATED.0 as u32;
    let text = |units: &[u16], status| {
        let end = units.iter().position(|unit| *unit == 0);
        let units = &units[..end.unwrap_or(units.len())];
        is_there(status).then(|| String::from_utf16_lossy(units))
    };
    let changed =
        u64::from(raw.changed.dwHighDateTime) << 32 | u64::from(raw.changed.dwLowDateTime);
    Row {
        address: text(&raw.address, raw.address_is).unwrap_or_default(),
        changed: if is_there(raw.changed_is) {
            // From tenths of a microsecond since 1601.
            (changed / 10_000_000).saturating_sub(11_644_473_600)
        } else {
            0
        },
        words: text(&raw.words, raw.words_is).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_should_have_every_word_in_it() {
        let words = ["final".to_owned(), "mix".to_owned()];
        let names = sql(Question::Names, &words);
        assert!(names.contains(r#"CONTAINS(System.FileName, '"final*" AND "mix*"')"#));
        assert!(!names.contains("AutoSummary"));
        let inside = sql(Question::Inside, &words);
        assert!(inside.contains(r#"CONTAINS(System.Search.Contents, '"final*" AND "mix*"')"#));
        assert!(inside.contains("AutoSummary") && inside.contains("'.docx'"));
        assert!(sql(Question::Folders, &words).contains("'Directory'"));
    }
}
