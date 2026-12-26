//! Paths and invented PDFs that several tests use.
#![allow(dead_code, reason = "no test program uses all of these")]

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::time::Duration;

use extraction::{Page, PageImage};
use worker::client::{LIMITS, Limits, Worker, WorkerError};
use worker::protocol::{Request, Response};

/// Tells a probe to use the same sandbox as the worker.
#[cfg(target_os = "macos")]
pub const SANDBOX: &str = worker::sandbox::PROFILE;
#[cfg(windows)]
pub const SANDBOX: &str = "container";

pub const PROBE: &str = env!("CARGO_BIN_EXE_probe");
pub const FIXTURES: [&str; 2] = ["discharge-summary", "lab-report"];

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Download it with `node scripts/fetch-pdfium.js`.
pub fn library() -> PathBuf {
    repository().join(if cfg!(windows) {
        "src-tauri/pdfium/bin/pdfium.dll"
    } else {
        "src-tauri/pdfium/lib/libpdfium.dylib"
    })
}

pub fn fixture_path(name: &str) -> PathBuf {
    repository().join("tests/fixtures").join(name)
}

pub fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(fixture_path(name)).unwrap()
}

pub fn probe(profile: &str, route: &str, target: &str) -> Command {
    let mut command = Command::new(PROBE);
    command.arg(library()).args([profile, route, target]);
    command
}

pub fn is_running(pid: u32) -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: signal 0 only checks that the process exists.
    unsafe {
        libc::kill(pid as i32, 0) == 0
    }
    #[cfg(windows)]
    {
        let filter = format!("PID eq {pid}");
        let list = Command::new("tasklist")
            .args(["/NH", "/FI", &filter])
            .output()
            .unwrap();
        assert!(list.status.success());
        String::from_utf8_lossy(&list.stdout).contains(&format!(" {pid} "))
    }
}

/// The test must not have waited for this process yet, so that the number is still its own.
pub fn kill(pid: u32) {
    #[cfg(target_os = "macos")]
    // SAFETY: see above.
    assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0);
    #[cfg(windows)]
    {
        let id = pid.to_string();
        let result = Command::new("taskkill").args(["/F", "/PID", &id]).output();
        assert!(result.unwrap().status.success());
    }
}

/// Other tests keep the computer busy, and a probe may crash, which macOS handles slowly.
pub const PATIENT: Limits = Limits {
    start: Duration::from_secs(30),
    finish: Duration::from_secs(30),
    ..LIMITS
};

pub fn start_probe(profile: &str, route: &str, target: &str) -> Result<Worker, WorkerError> {
    #[cfg(windows)]
    for file in [Path::new(PROBE), &library()] {
        worker::let_worker_read(file).unwrap();
    }
    Worker::start_command(probe(profile, route, target), PATIENT)
}

/// The variables that the worker gets on Windows. macOS has neither.
fn system_variables() -> impl Iterator<Item = (&'static str, std::ffi::OsString)> {
    let names = ["SystemRoot", "LOCALAPPDATA"].into_iter();
    names.filter_map(|name| Some((name, std::env::var_os(name)?)))
}

/// Sends documents to a probe without checking its sandbox, for the controls. The app cannot do
/// this.
pub struct Unchecked {
    child: Child,
    input: ChildStdin,
    output: ChildStdout,
}

impl Unchecked {
    pub fn start(profile: &str, route: &str, target: &str) -> Self {
        let mut child = probe(profile, route, target)
            .env_clear()
            .envs(system_variables())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let mut probe = Self {
            child,
            input,
            output,
        };
        assert!(matches!(probe.receive(), Response::Ready));
        probe
    }

    fn receive(&mut self) -> Response {
        Response::read(&mut self.output).unwrap().unwrap()
    }

    pub fn open(&mut self, pdf: Vec<u8>) -> Vec<Page> {
        Request::Open(pdf).write(&mut self.input).unwrap();
        match self.receive() {
            Response::Pages(pages) => pages,
            _ => panic!("the probe did not read the document"),
        }
    }

    pub fn draw(&mut self, page: u32) -> PageImage {
        Request::Draw(page).write(&mut self.input).unwrap();
        match self.receive() {
            Response::Image(image) => image,
            _ => panic!("the probe did not draw the page"),
        }
    }

    pub fn finish(mut self) -> io::Result<ExitStatus> {
        drop(self.input);
        self.child.wait()
    }
}

/// Builds a PDF from its objects. The first one must be the catalog.
fn pdf(objects: &[String]) -> Vec<u8> {
    let mut out = String::from("%PDF-1.4\n");
    let mut table = String::new();
    for (number, object) in (1..).zip(objects) {
        table += &format!("{:010} 00000 n \n", out.len());
        out += &format!("{number} 0 obj\n{object}\nendobj\n");
    }
    let (size, start) = (objects.len() + 1, out.len());
    out += &format!("xref\n0 {size}\n0000000000 65535 f \n{table}");
    out += &format!("trailer\n<</Size {size} /Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n");
    out.into_bytes()
}

fn stream(dictionary: &str, content: &str) -> String {
    let length = content.len();
    format!("<<{dictionary} /Length {length}>>\nstream\n{content}\nendstream")
}

/// One page whose content uses object 5 as the font or form named `X`.
fn page(resource: &str, content: &str, others: Vec<String>) -> Vec<u8> {
    let page = format!(
        "<</Type /Page /Parent 2 0 R /MediaBox [0 0 612 200] /Contents 4 0 R \
         /Resources <</{resource} <</X 5 0 R>>>>>>"
    );
    let mut objects = vec![
        "<</Type /Catalog /Pages 2 0 R>>".to_string(),
        "<</Type /Pages /Kids [3 0 R] /Count 1>>".to_string(),
        page,
        stream("", content),
    ];
    objects.extend(others);
    pdf(&objects)
}

/// Uses a font that the file names but does not contain, as many real PDFs do.
pub fn pdf_with_font(name: &str) -> Vec<u8> {
    let font =
        format!("<</Type /Font /Subtype /TrueType /BaseFont /{name} /Encoding /WinAnsiEncoding>>");
    let content = "BT /X 24 Tf 40 90 Td (Invented: take 5 mg twice daily) Tj ET";
    page("Font", content, vec![font])
}

/// The most pages that the app accepts, each with 110 lines of 20 short words in small print.
pub fn dense_pdf() -> Vec<u8> {
    let kids: Vec<String> = (0..extraction::MAX_PAGES)
        .map(|page| format!("{} 0 R", 4 + page * 2))
        .collect();
    let mut objects = vec![
        "<</Type /Catalog /Pages 2 0 R>>".to_string(),
        format!(
            "<</Type /Pages /Kids [{}] /Count {}>>",
            kids.join(" "),
            kids.len()
        ),
        "<</Type /Font /Subtype /Type1 /BaseFont /Helvetica>>".to_string(),
    ];
    let line = "(Dose 12.5 mg BID ) Tj ".repeat(5) + "T* ";
    let content = "BT /X 5 Tf 6.5 TL 40 750 Td ".to_string() + &line.repeat(110) + "ET";
    for page in 0..kids.len() {
        objects.push(format!(
            "<</Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {} 0 R \
             /Resources <</Font <</X 3 0 R>>>>>>",
            5 + page * 2
        ));
        objects.push(stream("", &content));
    }
    pdf(&objects)
}

/// A form field on a turned page, whose place is not known, and one with a control character.
pub fn pdf_with_unusual_fields() -> Vec<u8> {
    let field = |rest: &str| format!("<</Type /Annot /Subtype /Widget /FT /Tx /P 3 0 R {rest}>>");
    pdf(&[
        "<</Type /Catalog /Pages 2 0 R /AcroForm <</Fields [4 0 R 5 0 R] /NeedAppearances true>>>>"
            .to_string(),
        "<</Type /Pages /Kids [3 0 R] /Count 1>>".to_string(),
        "<</Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Rotate 90 /Annots [4 0 R 5 0 R]>>"
            .to_string(),
        field("/F 16 /T (a) /Rect [10 40 250 70] /V (Invented 5 mg)"),
        field("/T (b) /Rect [10 140 250 170] /V (\\376\\377\\000a\\000\\037\\000b)"),
    ])
}

/// Bold text, sideways text, a joined word, and a medicine that is crossed out.
pub fn pdf_with_marks() -> Vec<u8> {
    let font = "<</Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold>>".to_string();
    let content = "BT /X 10 Tf 40 150 Td (Invented: take 5 mg twice daily) Tj ET \
        BT /X 10 Tf 40 120 Td [(T) 33 (ake) -120 (10) -120 (mg twice daily)] TJ ET \
        BT /X 10 Tf 0 1 -1 0 500 40 Tm (Invented side note) Tj ET \
        BT /X 10 Tf 40 60 Td (Stop Zorvexa 5 mg) Tj ET 35 50 m 140 78 l S";
    page("Font", content, vec![font])
}

/// Text that is turned, mirrored, upside down, empty, or off the page.
pub fn pdf_with_unusual_positions() -> Vec<u8> {
    let font = "<</Type /Font /Subtype /TrueType /BaseFont /Helvetica>>".to_string();
    let content = [
        "1 0 0 1 40 90",
        "-1 0 0 1 300 90",
        "1 0 0 -1 40 120",
        "-1 0 0 -1 300 60",
        "0 1 -1 0 400 50",
        "0 -1 -1 0 450 150",
        "0.7 0.7 -0.7 0.7 500 50",
        "0 0 0 1 550 90",
        "1 0 0 1 -5000 90",
        "1 0 0 1 40 9000",
    ]
    .map(|matrix| {
        format!("BT /X 24 Tf {matrix} Tm (5 mg) Tj ET BT /X -9 Tf {matrix} Tm (7 mg) Tj ET ")
    })
    .concat();
    page("Font", &content, vec![font])
}

/// Uses a Chinese font that the file does not contain.
pub fn pdf_with_chinese_font() -> Vec<u8> {
    let objects = [
        "<</Type /Font /Subtype /Type0 /BaseFont /STSong-Light /Encoding /UniGB-UCS2-H \
         /DescendantFonts [6 0 R]>>",
        "<</Type /Font /Subtype /CIDFontType0 /BaseFont /STSong-Light /FontDescriptor 7 0 R \
         /CIDSystemInfo <</Registry (Adobe) /Ordering (GB1) /Supplement 4>>>>",
        "<</Type /FontDescriptor /FontName /STSong-Light /Flags 6 /FontBBox [0 -200 1000 900] \
         /ItalicAngle 0 /Ascent 880 /Descent -120 /CapHeight 880 /StemV 93>>",
    ];
    let content = "BT /X 24 Tf 40 90 Td <4E2D65876D4B8BD5> Tj ET";
    page("Font", content, objects.map(String::from).to_vec())
}

/// A small file that keeps PDFium busy for a long time: six levels of forms, where each one draws
/// the next one twenty times. Every test that uses it stops the worker early.
pub fn slow_pdf() -> Vec<u8> {
    let form = "/Type /XObject /Subtype /Form /BBox [0 0 612 200]";
    let mut forms: Vec<String> = (6..11)
        .map(|next| {
            let resources = format!("{form} /Resources <</XObject <</X {next} 0 R>>>>");
            stream(&resources, &"/X Do ".repeat(20))
        })
        .collect();
    forms.push(stream(form, "0 0 1 1 re f"));
    page("XObject", &"/X Do ".repeat(20), forms)
}

/// Exit codes of the probe.
pub const WORKED: Option<i32> = Some(10);
pub const BLOCKED: Option<i32> = Some(11);
pub const FAILED: Option<i32> = Some(12);
