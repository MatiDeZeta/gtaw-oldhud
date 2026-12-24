//! Just enough of the PE format to answer the questions in `verify`.

/// A resource's type or name.
#[derive(Debug, PartialEq)]
pub enum Id {
    Number(u32),
    Name(String),
}

#[derive(Debug)]
pub struct Image {
    pub is_x64_dll: bool,
    pub managed: bool,
    /// `DllCharacteristics`.
    pub flags: u16,
    pub cet: bool,
    pub dependent_load_flags: u16,
    pub exports: Vec<String>,
    pub imports: Vec<String>,
    /// Every resource, as its type and its name.
    pub resources: Vec<(Id, Id)>,
}

const EXPORT: usize = 0;
const IMPORT: usize = 1;
const RESOURCE: usize = 2;
const DEBUG: usize = 6;
const LOAD_CONFIG: usize = 10;
const CLR: usize = 14;

struct File<'a> {
    data: &'a [u8],
    /// Virtual address, size and file offset of each section.
    sections: Vec<(usize, usize, usize)>,
}

impl File<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(
            self.data.get(at..at.checked_add(2)?)?.try_into().ok()?,
        ))
    }

    fn u32(&self, at: usize) -> Option<usize> {
        let bytes = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    }

    /// Where a virtual address is in the file.
    fn at(&self, address: usize) -> Option<usize> {
        self.sections
            .iter()
            .find(|(start, size, _)| (*start..start + size).contains(&address))
            .map(|(start, _, file)| file + (address - start))
    }

    fn text(&self, address: usize) -> Option<String> {
        let rest = self.data.get(self.at(address)?..)?;
        let end = rest.iter().position(|b| *b == 0)?;
        Some(String::from_utf8_lossy(&rest[..end]).into_owned())
    }
}

impl Image {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let mut file = File {
            data,
            sections: Vec::new(),
        };
        let header = file.u32(0x3C)?;
        if data.get(..2)? != b"MZ" || data.get(header..header.checked_add(4)?)? != b"PE\0\0" {
            return None;
        }
        let coff = header + 4;
        let optional = coff + 20;
        // PE32+, which is the 64-bit format.
        if file.u16(optional)? != 0x20B {
            return None;
        }
        let table = optional + usize::from(file.u16(coff + 16)?);
        for i in 0..usize::from(file.u16(coff + 2)?) {
            let section = table + 40 * i;
            let size = file.u32(section + 8)?.max(file.u32(section + 16)?);
            let place = (file.u32(section + 12)?, size, file.u32(section + 20)?);
            file.sections.push(place);
        }

        let count = file.u32(optional + 108)?;
        let directory = |i: usize| -> Option<(usize, usize)> {
            let entry = optional + 112 + 8 * i;
            let (address, size) = (file.u32(entry)?, file.u32(entry + 4)?);
            (i < count && address != 0).then_some((address, size))
        };

        Some(Self {
            is_x64_dll: file.u16(coff)? == 0x8664 && file.u16(coff + 18)? & 0x2000 != 0,
            managed: directory(CLR).is_some(),
            flags: file.u16(optional + 70)?,
            cet: directory(DEBUG).is_some_and(|d| cet(&file, d).unwrap_or(false)),
            dependent_load_flags: directory(LOAD_CONFIG)
                .and_then(|(address, _)| file.u16(file.at(address)? + 78))
                .unwrap_or(0),
            exports: match directory(EXPORT) {
                Some((address, _)) => exports(&file, address)?,
                None => Vec::new(),
            },
            imports: match directory(IMPORT) {
                Some((address, _)) => imports(&file, address)?,
                None => Vec::new(),
            },
            resources: match directory(RESOURCE) {
                Some((address, _)) => resources(&file, file.at(address)?)?,
                None => Vec::new(),
            },
        })
    }
}

fn exports(file: &File, address: usize) -> Option<Vec<String>> {
    let table = file.at(address)?;
    let names = file.u32(table + 32)?;
    (0..file.u32(table + 24)?)
        .map(|i| file.text(file.u32(file.at(names)? + 4 * i)?))
        .collect()
}

fn imports(file: &File, address: usize) -> Option<Vec<String>> {
    let table = file.at(address)?;
    (0..)
        .map(|i| file.u32(table + 20 * i + 12))
        .take_while(|name| *name != Some(0))
        .map(|name| file.text(name?))
        .collect()
}

/// Whether the extended DLL characteristics, which live in a debug entry, include CET.
fn cet(file: &File, (address, size): (usize, usize)) -> Option<bool> {
    const EXTENDED_CHARACTERISTICS: usize = 20;
    let table = file.at(address)?;
    for entry in (table..table + size).step_by(28) {
        if file.u32(entry + 12)? == EXTENDED_CHARACTERISTICS {
            return Some(file.u32(file.u32(entry + 24)?)? & 1 != 0);
        }
    }
    Some(false)
}

/// The type and name of every resource. The tree is three levels deep: type, name, language.
fn resources(file: &File, base: usize) -> Option<Vec<(Id, Id)>> {
    const SUBTREE: usize = 0x8000_0000;
    let entries = |table: usize| -> Option<Vec<(usize, usize)>> {
        let count = file.u16(table + 12)? + file.u16(table + 14)?;
        (0..usize::from(count))
            .map(|i| Some((file.u32(table + 16 + 8 * i)?, file.u32(table + 20 + 8 * i)?)))
            .collect()
    };
    let id = |field: usize| -> Option<Id> {
        if field & SUBTREE == 0 {
            return Some(Id::Number(field as u32));
        }
        let at = base + (field & !SUBTREE);
        let text: Option<Vec<u16>> = (1..=usize::from(file.u16(at)?))
            .map(|i| file.u16(at + 2 * i))
            .collect();
        Some(Id::Name(String::from_utf16_lossy(&text?)))
    };

    let mut found = Vec::new();
    for (kind, names) in entries(base)? {
        for (name, _) in entries(base + (names & !SUBTREE))? {
            found.push((id(kind)?, id(name)?));
        }
    }
    Some(found)
}
