//! What drivers keep to themselves, such as printing fast or without a margin, is only
//! told by name, in a small document: a print ticket.

use windows::Win32::Graphics::Printing::PrintTicket::*;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{IStream, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::core::{HSTRING, Result};

use super::{Mode, Quality};

const QUALITY: &str = "PageOutputQuality";
const BORDERLESS: &str = "PageBorderless";

/// What a driver offers, and what of it is chosen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Offer {
    pub quality: Quality,
    /// Up to the edge of the paper.
    pub borderless: bool,
    pub is_borderless: bool,
}

struct Provider(HPTPROVIDER);

impl Drop for Provider {
    fn drop(&mut self) {
        // SAFETY: it was opened by us and is not used any more.
        let _ = unsafe { PTCloseProvider(self.0) };
    }
}

fn stream(text: &str) -> Result<IStream> {
    // SAFETY: the text outlives the calls.
    unsafe {
        let s = CreateStreamOnHGlobal(Default::default(), true)?;
        s.Write(text.as_ptr().cast(), text.len() as u32, None).ok()?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        Ok(s)
    }
}

fn contents(s: &IStream) -> Result<String> {
    // SAFETY: the buffer is as long as the call is told.
    unsafe {
        let mut end = 0;
        s.Seek(0, STREAM_SEEK_END, Some(&mut end))?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        let (mut data, mut read) = (vec![0u8; end as usize], 0);
        s.Read(data.as_mut_ptr().cast(), end as u32, Some(&mut read)).ok()?;
        s.Seek(0, STREAM_SEEK_SET, None)?;
        data.truncate(read as usize);
        Ok(String::from_utf8_lossy(&data).into_owned())
    }
}

/// The names of the options of a feature, without what is before the colon.
fn options<'a>(xml: &'a str, feature: &str) -> Vec<&'a str> {
    let name = format!(":{feature}\"");
    let Some(at) = xml.find(&name) else { return Vec::new() };
    let rest = &xml[at + name.len()..];
    let rest = &rest[..rest.find(":Feature>").unwrap_or(rest.len())];
    let one = |part: &'a str| {
        let tag = &part[..part.find('>')?];
        let name = tag.split("name=\"").nth(1)?.split('"').next()?;
        // Those of the makers of printers mean something else in every driver.
        name.strip_prefix("psk:")
    };
    rest.split(":Option").skip(1).filter_map(one).collect()
}

fn quality(name: &str) -> Option<Quality> {
    match name {
        "Draft" => Some(Quality::Draft),
        "Normal" => Some(Quality::Medium),
        "High" => Some(Quality::High),
        _ => None,
    }
}

fn wish(new: Quality, borderless: Option<bool>) -> String {
    let feature = |name: &str, option: &str| {
        format!(r#"<psf:Feature name="psk:{name}"><psf:Option name="psk:{option}"/></psf:Feature>"#)
    };
    let new = match new {
        Quality::Usual => String::new(),
        Quality::Draft => feature(QUALITY, "Draft"),
        Quality::Medium => feature(QUALITY, "Normal"),
        Quality::High => feature(QUALITY, "High"),
    };
    let edge = |on: bool| feature(BORDERLESS, if on { "Borderless" } else { "None" });
    let edge = borderless.map(edge).unwrap_or_default();
    let schema = "http://schemas.microsoft.com/windows/2003/08/printing/printschema";
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><psf:PrintTicket version="1" xmlns:psf="{schema}framework" xmlns:psk="{schema}keywords">{new}{edge}</psf:PrintTicket>"#
    )
}

impl Provider {
    fn open(printer: &str) -> Result<Self> {
        // SAFETY: the name outlives the call.
        unsafe { PTOpenProvider(&HSTRING::from(printer), 1) }.map(Self)
    }

    fn ticket(&self, mode: &Mode) -> Result<IStream> {
        let s = stream("")?;
        let (bytes, at) = mode.bytes();
        // SAFETY: the mode is as long as it says itself, which is checked by `bytes`.
        unsafe { PTConvertDevModeToPrintTicket(self.0, bytes, at.cast(), kPTJobScope, &s)? };
        // SAFETY: plain COM call on a live object.
        unsafe { s.Seek(0, STREAM_SEEK_SET, None)? };
        Ok(s)
    }
}

pub fn offer(printer: &str, mode: &Mode) -> Result<Offer> {
    let p = Provider::open(printer)?;
    let able = stream("")?;
    // SAFETY: the provider is open, and both streams are alive.
    unsafe { PTGetPrintCapabilities(p.0, None, &able, None)? };
    let (able, now) = (contents(&able)?, contents(&p.ticket(mode)?)?);
    let chosen = options(&now, QUALITY).first().and_then(|n| quality(n));
    Ok(Offer {
        quality: chosen.unwrap_or_default(),
        borderless: options(&able, BORDERLESS).contains(&"Borderless"),
        is_borderless: options(&now, BORDERLESS).first() == Some(&"Borderless"),
    })
}

/// The same mode with these wishes, as far as the driver can meet them.
pub fn with(printer: &str, mode: &Mode, new: Quality, borderless: Option<bool>) -> Result<Mode> {
    let p = Provider::open(printer)?;
    let (from, wish, made) = (p.ticket(mode)?, stream(&wish(new, borderless))?, stream("")?);
    let (mut size, mut data) = (0, std::ptr::null_mut());
    // SAFETY: all streams are alive; the memory that is returned is copied before it is
    // given back.
    unsafe {
        PTMergeAndValidatePrintTicket(p.0, &from, &wish, kPTJobScope, &made, None)?;
        made.Seek(0, STREAM_SEEK_SET, None)?;
        let base = kUserDefaultDevmode;
        PTConvertPrintTicketToDevMode(p.0, &made, base, kPTJobScope, &mut size, &mut data, None)?;
        let mode = Mode::copied(data.cast(), size as usize);
        PTReleaseMemory(data.cast())?;
        Ok(mode)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_found_by_name() {
        let xml = r#"<psf:Feature name="psk:PageOutputQuality"><psf:Property name="x"/>
            <psf:Option name="psk:High" constrained="psk:None"><a/></psf:Option>
            <psf:Option name="ns0000:Custom"/><psf:Option constrained="a" name="psk:Draft"/>
            </psf:Feature><psf:Feature name="psk:PageBorderless"><psf:Option name="psk:None"/>
            </psf:Feature>"#;
        assert_eq!(options(xml, QUALITY), ["High", "Draft"]);
        assert_eq!(options(xml, BORDERLESS), ["None"]);
        assert!(options(xml, "PageMediaType").is_empty());
        assert_eq!(options(&wish(Quality::Draft, Some(true)), QUALITY), ["Draft"]);
        assert_eq!(options(&wish(Quality::Usual, Some(false)), BORDERLESS), ["None"]);
    }
}
