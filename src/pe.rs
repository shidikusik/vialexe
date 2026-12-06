use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Image {
    pub machine: u16,
    pub subsystem: u16,
}

impl Image {
    pub fn read(path: &Path) -> io::Result<Self> {
        Self::parse(File::open(path)?)
    }

    fn parse(mut file: impl Read + Seek) -> io::Result<Self> {
        let invalid = || io::Error::new(io::ErrorKind::InvalidData, "Invalid Windows EXE header");
        let mut dos = [0; 64];
        file.read_exact(&mut dos)?;
        let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
        if &dos[..2] != b"MZ" || offset < dos.len() as u32 {
            return Err(invalid());
        }
        file.seek(SeekFrom::Start(u64::from(offset)))?;
        let mut header = [0; 24];
        file.read_exact(&mut header)?;
        let word = |offset| u16::from_le_bytes([header[offset], header[offset + 1]]);
        let section_count = word(6);
        let optional_size = word(20);
        let characteristics = word(22);
        if &header[..4] != b"PE\0\0"
            || characteristics & 0x0002 == 0
            || characteristics & 0x2000 != 0
            || section_count == 0
            || optional_size < 70
        {
            return Err(invalid());
        }
        let mut optional = [0; 70];
        file.read_exact(&mut optional)?;
        let minimum_optional_size = match u16::from_le_bytes([optional[0], optional[1]]) {
            0x10b => 96,
            0x20b => 112,
            _ => return Err(invalid()),
        };
        let sections_end =
            u64::from(offset) + 24 + u64::from(optional_size) + 40 * u64::from(section_count);
        if optional_size < minimum_optional_size || file.seek(SeekFrom::End(0))? < sections_end {
            return Err(invalid());
        }
        Ok(Self {
            machine: word(4),
            subsystem: u16::from_le_bytes([optional[68], optional[69]]),
        })
    }

    pub fn architecture(self) -> String {
        match self.machine {
            0x014c => "x86".into(),
            0x8664 => "x86-64".into(),
            0xaa64 => "ARM64".into(),
            0xa641 => "ARM64EC".into(),
            0xa64e => "ARM64X".into(),
            0x01c4 => "ARM32".into(),
            machine => format!("PE 0x{machine:04X}"),
        }
    }

    pub fn graphical(self) -> bool {
        self.subsystem == 2
    }

    pub fn desktop(self) -> bool {
        matches!(self.subsystem, 2 | 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn distinguishes_desktop_exe_from_dll_and_truncated_headers() {
        let mut bytes = [0; 240];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60] = 64;
        bytes[64..68].copy_from_slice(b"PE\0\0");
        bytes[68..70].copy_from_slice(&0x8664_u16.to_le_bytes());
        bytes[70] = 1;
        bytes[84] = 112;
        bytes[86] = 2;
        bytes[88..90].copy_from_slice(&0x20b_u16.to_le_bytes());
        bytes[156] = 2;
        let image = Image::parse(Cursor::new(bytes)).unwrap();
        assert_eq!(image.architecture(), "x86-64");
        assert!(image.graphical());
        assert!(Image::parse(Cursor::new(&bytes[..239])).is_err());
        bytes[156] = 3;
        assert!(!Image::parse(Cursor::new(bytes)).unwrap().graphical());
        bytes[87] = 0x20;
        assert!(Image::parse(Cursor::new(bytes)).is_err());
    }
}
