//! Searching the web for a picture.
//!
//! None of the search engines has a way in for programs that needs no account.
//! What they do have is a form on their page. So the browser gets a page from us
//! that sends the picture the same way and goes to the results by itself: with
//! the settings, the language and the account the user has there.

use windows::Win32::Graphics::Imaging::IWICImagingFactory;

use crate::decode::{self, Pixels};
use crate::{export, web};

/// They make pictures smaller themselves, and answer sooner to these.
const SIDE: u32 = 1200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Engine {
    Google,
    Yandex,
    Bing,
}

impl Engine {
    pub const ALL: [Self; 3] = [Self::Google, Self::Yandex, Self::Bing];
}

/// Returns the address of a page that begins the search.
pub fn prepare(f: &IWICImagingFactory, engine: Engine, picture: &Pixels) -> Result<String, String> {
    let small = decode::shrunk(f, picture, SIDE).map_err(|e| e.message())?;
    let jpeg = export::jpeg(f, small, None, 88).map_err(|e| e.message())?;
    web::show_once(page(engine, &base64(&jpeg))).map_err(|e| e.to_string())
}

fn page(engine: Engine, picture: &str) -> String {
    // Google refuses forms from strangers, but not from those who do not say
    // where they come from.
    const START: &str = "<!doctype html><meta charset=utf-8><title>Mite</title>\
        <meta name=referrer content=no-referrer><meta name=color-scheme content=\"light dark\">\
        <body style=\"font:16px system-ui;display:grid;place-items:center;height:90vh\"><p id=p>…";
    const FILE: &str = "const b=Uint8Array.from(atob(d),c=>c.charCodeAt(0));";
    let rest = match engine {
        Engine::Google => format!(
            "<form id=f method=post enctype=multipart/form-data \
             action=\"https://lens.google.com/v3/upload\">\
             <input type=file name=encoded_image id=i hidden></form><script>\
             const d=\"{picture}\";{FILE}const t=new DataTransfer();\
             t.items.add(new File([b],\"image.jpg\",{{type:\"image/jpeg\"}}));\
             i.files=t.files;f.submit()</script>"
        ),
        Engine::Yandex => format!(
            "<script>const d=\"{picture}\";{FILE}\
             fetch(\"https://yandex.ru/images-apphost/image-download?cbird=111\
             &images_avatars_size=preview&images_avatars_namespace=images-cbir\",\
             {{method:\"POST\",headers:{{\"Content-Type\":\"image/jpeg\"}},body:b}})\
             .then(r=>r.json()).then(r=>location.replace(\
             \"https://yandex.ru/images/search?rpt=imageview&url=\"\
             +encodeURIComponent(r.sizes.orig.path)+\"&cbir_id=\"+encodeURIComponent(r.cbir_id)))\
             .catch(e=>p.textContent=\"yandex.ru: \"+e.message)</script>"
        ),
        Engine::Bing => format!(
            "<form id=f method=post enctype=multipart/form-data \
             action=\"https://www.bing.com/images/search?view=detailv2&iss=sbiupload\
             &FORM=SBIIDP&sbisrc=ImgPaste&idpbck=1\">\
             <input type=hidden name=cbir value=sbi>\
             <input type=hidden name=imageBin value=\"{picture}\"></form>\
             <script>f.submit()</script>"
        ),
    };
    format!("{START}{rest}")
}

fn base64(data: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for three in data.chunks(3) {
        let v = three.iter().fold(0u32, |v, b| v << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 {
            out.push(match i <= three.len() {
                true => char::from(LETTERS[(v >> (18 - 6 * i) & 63) as usize]),
                false => '=',
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_like_everywhere() {
        for (plain, coded) in
            [("", ""), ("M", "TQ=="), ("Ma", "TWE="), ("Man", "TWFu"), ("Many", "TWFueQ==")]
        {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }

    /// Prints the addresses of three pages to try in a browser within a minute.
    #[test]
    #[ignore = "needs somebody who opens the pages"]
    fn pages() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        // SAFETY: first COM call of this thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let f = decode::factory().unwrap();
        let path = std::env::var("MITE_PICTURE").unwrap();
        let picture = decode::decode(&f, path.as_ref(), None).unwrap().pixels;
        for engine in Engine::ALL {
            println!("{engine:?} {}", prepare(&f, engine, &picture).unwrap());
        }
        std::thread::sleep(std::time::Duration::from_secs(58));
    }
}
