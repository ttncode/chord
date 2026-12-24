//! What `cpa`, `cpr` and `cpf` copy from the path of a file or the address of a link.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Path,
    /// A file's path from its project folder, or a link's path on its site.
    RelativePath,
    Name,
}

/// Script links (`javascript:`) and in-app ones hold no address worth copying.
pub fn is_address(value: &str) -> bool {
    value.contains("://")
}

/// `project` finds the project folder a file belongs to; without one its relative path is the full one.
pub fn copied(link: &str, part: Part, project: impl Fn(&str) -> Option<String>) -> String {
    let Some((_, after_scheme)) = link.split_once("://") else { return copied_from_file(link, part, project) };
    let (host, on_site) = after_scheme.find('/').map_or((after_scheme, "/"), |i| after_scheme.split_at(i));
    match part {
        Part::Path => link.to_string(),
        Part::RelativePath => on_site.to_string(),
        Part::Name => {
            let page = on_site.split(['?', '#']).next().unwrap_or_default();
            let name = page.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            if name.is_empty() { host.to_string() } else { percent_decoded(name) }
        }
    }
}

fn copied_from_file(path: &str, part: Part, project: impl Fn(&str) -> Option<String>) -> String {
    let separators = ['\\', '/'];
    match part {
        Part::Path => path.to_string(),
        Part::RelativePath => match project(path).and_then(|folder| path.strip_prefix(folder.as_str()).map(str::to_string)) {
            Some(inside) if inside.is_empty() => ".".to_string(),
            Some(inside) => inside.trim_start_matches(separators).replace('\\', "/"),
            None => path.to_string(),
        },
        Part::Name => path.trim_end_matches(separators).rsplit(separators).next().unwrap_or_default().to_string(),
    }
}

/// `my%20file.pdf` → `my file.pdf`; unchanged when that gives no valid text.
fn percent_decoded(name: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = name.as_bytes();
    while let [first, after @ ..] = rest {
        let hex = after.get(..2).filter(|_| *first == b'%').and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|_| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(link: &str, project: Option<&str>) -> [String; 3] {
        [Part::Path, Part::RelativePath, Part::Name].map(|part| copied(link, part, |_| project.map(str::to_string)))
    }

    #[test]
    fn a_file_in_a_project() {
        let file = r"C:\workspace\chord\src\win.rs";
        assert_eq!(parts(file, Some(r"C:\workspace\chord")), [file, "src/win.rs", "win.rs"]);
        assert_eq!(parts(r"C:\code", Some(r"C:\code")), [r"C:\code", ".", "code"]);
    }

    #[test]
    fn a_file_outside_a_project_has_only_its_full_path() {
        let file = r"C:\Users\me\Downloads\report.pdf";
        assert_eq!(parts(file, None), [file, file, "report.pdf"]);
        assert_eq!(parts(r"D:\", None), [r"D:\", r"D:\", "D:"]);
    }

    #[test]
    fn a_link() {
        let link = "https://site.com/docs/my%20file.pdf?page=2#top";
        assert_eq!(parts(link, None), [link, "/docs/my%20file.pdf?page=2#top", "my file.pdf"]);
        assert_eq!(parts("https://site.com", None), ["https://site.com", "/", "site.com"]);
        assert_eq!(parts("https://site.com/docs/", None)[2], "docs");
        assert_eq!(parts("https://site.com/100%", None)[2], "100%");
    }

    #[test]
    fn script_links_are_no_address() {
        assert!(is_address("file:///C:/a.txt"));
        assert!(!is_address("javascript:void(0)"));
        assert!(!is_address(""));
    }
}
