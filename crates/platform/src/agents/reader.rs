use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

const START: &str = r#"
file=./.local/bin/smooth-t3-wsl
if [ ! -e "$file" ] && [ ! -L "$file" ]; then echo missing; exit; fi
[ -f "$file" ] && [ -x "$file" ] || exit 1
stat -c '%d:%i:%s:%z' "$file" || exit 1
exec "$file"
"#;

// Link only a complete, runnable copy, and never replace a file the user already has.
const INSTALL: &str = r#"
set -eu
umask 077
mkdir -p .local/bin
file=.local/bin/smooth-t3-wsl
tmp=$(mktemp "$file.XXXXXX")
trap 'rm -f "$tmp"' EXIT
cat > "$tmp"
test "$(wc -c < "$tmp")" -eq "$1"
chmod 700 "$tmp"
"$tmp" --check
ln -T "$tmp" "$file"
"#;

// A manual install may differ from the bundle. Only remove the file shown when the user confirmed.
const REMOVE: &str = r#"
set -eu
file=./.local/bin/smooth-t3-wsl
test -f "$file"
test ! -L "$file"
test "$(stat -c '%d:%i:%s:%z' "$file")" = "$1"
rm "$file"
"#;

pub(super) fn change(file: &super::ReaderFile, bytes: &'static [u8]) -> bool {
    if !super::runs(&file.distro) {
        return false;
    }
    let (script, arg, input) = match &file.stamp {
        Some(stamp) => (REMOVE, stamp.clone(), &[][..]),
        None if !bytes.is_empty() => (INSTALL, bytes.len().to_string(), bytes),
        None => return false,
    };
    super::exchange(&["-d", &file.distro, "--cd", "~", "--exec", "sh", "-c", script, "sh", &arg], input).is_some()
}

pub(super) struct Reader {
    child: Child,
    lines: Receiver<Vec<u8>>,
}

impl Reader {
    pub(super) fn start(distro: &str, file: &mut Option<super::ReaderFile>) -> Option<Self> {
        if !super::runs(distro) {
            return None;
        }
        let args = ["-d", distro, "--cd", "~", "--exec", "sh", "-c", START];
        let child = super::wsl(&args).stdin(Stdio::piped()).spawn().ok()?;
        let (tx, lines) = sync_channel(0);
        let mut reader = Self { child, lines };
        let mut out = BufReader::new(reader.child.stdout.take()?);
        // A stalled pipe must not hold up the worker when the distribution shuts down.
        std::thread::Builder::new()
            .name("t3-wsl".into())
            .spawn(move || loop {
                let mut line = Vec::new();
                if out.by_ref().take(8 << 20).read_until(b'\n', &mut line).is_err() || !line.ends_with(b"\n") || tx.send(line).is_err() {
                    break;
                }
            })
            .ok()?;
        let line = reader.lines.recv_timeout(Duration::from_secs(5)).ok()?;
        let status = std::str::from_utf8(line.trim_ascii()).ok()?;
        let present = status != "missing";
        *file = Some(super::ReaderFile { distro: distro.into(), stamp: present.then(|| status.into()) });
        present.then_some(reader)
    }

    pub(super) fn poll(&mut self) -> Option<Vec<u8>> {
        self.child.stdin.as_mut()?.write_all(b"?").ok()?;
        self.lines.recv_timeout(Duration::from_secs(5)).ok()
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
