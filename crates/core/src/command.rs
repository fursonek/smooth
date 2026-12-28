//! Commands typed into search, such as `> ipconfig /all`, and how each shell gets them exactly as they were typed.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    PowerShell,
    Cmd,
    Terminal,
}
impl Shell {
    /// The terminal is last: whether it is there is known a little later than the others, and nothing may move under a choice.
    pub const ALL: [Shell; 3] = [Shell::PowerShell, Shell::Cmd, Shell::Terminal];

    pub fn name(self) -> &'static str {
        match self {
            Shell::PowerShell => "PowerShell",
            Shell::Cmd => "Command Prompt",
            Shell::Terminal => "Windows Terminal (PowerShell)",
        }
    }
}

/// The command after a leading `>`, or the wide one of Chinese and Japanese keyboards. It is empty while nothing follows it. `None`: this is an ordinary search.
pub fn typed(query: &str) -> Option<&str> {
    query.trim_start().strip_prefix(['>', '＞']).map(str::trim)
}

/// The program and its arguments that run a command and leave the window open. `system` is the system folder of Windows,
/// `aliases` the one with the names apps from the Store can be started by. Both make full paths, so that a program of the
/// same name in another folder is never started instead. `None`: it could not be passed on whole, and half a command may do anything.
pub fn start(shell: Shell, command: &str, system: &str, aliases: &str) -> Option<(String, String)> {
    // Windows would take a zero for the end, and a shell would take a new line for another command.
    if command.is_empty() || command.contains(['\0', '\r', '\n']) {
        return None;
    }
    let powershell = format!(r"{system}\WindowsPowerShell\v1.0\powershell.exe");
    // In base64 there is nothing left to quote, for PowerShell or for whoever hands it on.
    let encoded = || format!("-NoExit -EncodedCommand {}", base64(&command.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()));
    let (program, args) = match shell {
        // The terminal takes a `;` for the end of a command of its own, even between quotes. The folder is the one it is started in.
        Shell::Terminal => (format!(r"{aliases}\wt.exe"), format!("new-tab -d . \"{powershell}\" {}", encoded())),
        Shell::PowerShell => (powershell, encoded()),
        // With `/s` exactly the first and the last quote are taken away. Without it that depends on what is between them.
        Shell::Cmd => (format!(r"{system}\cmd.exe"), format!("/s /k \"{command}\"")),
    };
    (program.encode_utf16().count() + args.encode_utf16().count() + 4 <= most(shell)).then_some((program, args))
}

/// The longest line each of them takes, with the program in quotes in front and the zero at the end. Windows itself could
/// take 32,767, but the function that asks for administrator rights gives up a little earlier.
fn most(shell: Shell) -> usize {
    if shell == Shell::Cmd {
        8191
    } else {
        32_000
    }
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = c.iter().fold(0, |n, b| n << 8 | *b as usize) << (8 * (3 - c.len()));
        s.extend((0..4).map(|i| if i <= c.len() { LETTERS[n >> (18 - 6 * i) & 63] as char } else { '=' }));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEM: &str = r"C:\Windows\System32";
    const ALIASES: &str = r"C:\Users\Jan Kowalski\AppData\Local\Microsoft\WindowsApps";
    const AWKWARD: [&str; 12] = [
        "ipconfig /all",
        r#"echo "a & b" & echo c"#,
        r#""C:\Program Files\x.exe" "one two""#,
        "echo a; echo b",
        "echo %PATH% 100%",
        "echo $x $(1+1) `n",
        "echo zażółć Привет 日本 😀",
        r"dir C:\",
        r#"dir "C:\Program Files\""#,
        r#"echo "never closed"#,
        "echo a  b\t c",
        "a",
    ];

    fn of(shell: Shell, command: &str) -> Option<(String, String)> {
        start(shell, command, SYSTEM, ALIASES)
    }
    fn unbase64(s: &str) -> Vec<u8> {
        let value = |c: u8| "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".bytes().position(|l| l == c).unwrap() as u32;
        assert_eq!(s.len() % 4, 0);
        let mut out = vec![];
        for c in s.as_bytes().chunks(4) {
            let used: Vec<u32> = c.iter().filter(|c| **c != b'=').map(|c| value(*c)).collect();
            let n = used.iter().fold(0, |n, v| n << 6 | v) << (6 * (4 - used.len()));
            out.extend(&n.to_be_bytes()[1..used.len()]);
        }
        out
    }
    fn decoded(args: &str) -> String {
        let b = unbase64(args.rsplit(' ').next().unwrap());
        String::from_utf16(&b.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn only_what_starts_with_the_sign_is_a_command() {
        assert_eq!(typed("> ipconfig /all"), Some("ipconfig /all"));
        assert_eq!(typed("  >dir  "), Some("dir"));
        assert_eq!(typed("> echo  a   b > c.txt"), Some("echo  a   b > c.txt"));
        assert_eq!((typed(">"), typed(">  "), typed("＞ dir")), (Some(""), Some(""), Some("dir")));
        assert_eq!((typed(""), typed("ipconfig"), typed("a > b"), typed("2 > 1")), (None, None, None, None));
    }
    #[test]
    fn base64_is_what_everybody_else_writes() {
        for (plain, b) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("fooba", "Zm9vYmE="), ("foobar", "Zm9vYmFy")] {
            assert_eq!(base64(plain.as_bytes()), b);
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(unbase64(&base64(&all)), all);
        assert!(base64(&[0xfb, 0xff]).starts_with("+/"));
    }
    #[test]
    fn the_command_prompt_gets_it_between_two_quotes() {
        for c in AWKWARD {
            let (program, args) = of(Shell::Cmd, c).unwrap();
            assert_eq!(program, r"C:\Windows\System32\cmd.exe");
            assert_eq!(args.strip_prefix("/s /k \"").and_then(|a| a.strip_suffix('"')), Some(c));
        }
    }
    #[test]
    fn powershell_gets_it_encoded() {
        for c in AWKWARD {
            let (program, args) = of(Shell::PowerShell, c).unwrap();
            assert_eq!(program, r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
            assert!(args.starts_with("-NoExit -EncodedCommand "));
            assert_eq!(decoded(&args), c);
        }
        assert_eq!(of(Shell::PowerShell, "dir").unwrap().1, "-NoExit -EncodedCommand ZABpAHIA");
    }
    #[test]
    fn the_terminal_finds_nothing_of_its_own_in_it() {
        for c in AWKWARD {
            let (program, args) = of(Shell::Terminal, c).unwrap();
            assert_eq!(program, format!(r"{ALIASES}\wt.exe"));
            assert!(args.starts_with(r#"new-tab -d . "C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe" -NoExit -EncodedCommand "#));
            assert!(!args.contains(';'));
            assert_eq!(decoded(&args), c);
        }
    }
    #[test]
    fn what_cannot_be_passed_on_whole_is_not_run() {
        for s in Shell::ALL {
            for c in ["", "echo a\0 b", "echo a\necho b", "echo a\r"] {
                assert_eq!(of(s, c), None, "{c:?}");
            }
            // The longest that fits is whole, and one more letter is too much.
            let (mut n, mut over) = (1, 40_000);
            while over - n > 1 {
                let half = (n + over) / 2;
                *(if of(s, &"x".repeat(half)).is_some() { &mut n } else { &mut over }) = half;
            }
            let (program, args) = of(s, &"x".repeat(n)).unwrap();
            let (line, most) = (format!("\"{program}\" {args}\0").len(), most(s));
            assert!(line <= most && line + 8 > most, "{s:?} {line}");
            assert!(of(s, &"x".repeat(100_000)).is_none());
        }
        // Counted the way Windows does, where such a face is two.
        assert!(of(Shell::Cmd, &"😀".repeat(4000)).is_some() && of(Shell::Cmd, &"😀".repeat(4100)).is_none());
    }
}
