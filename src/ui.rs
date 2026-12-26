//! Choosing a setting and reading a value.

use std::io::{BufRead, IsTerminal, Read, Write};
use std::process::{Command, Stdio};

use anyhow::{Context, Result};

use crate::exit;
use crate::settings::{Example, sh_quote};

/// Exit status for a cancelled choice, as from Ctrl-C.
const CANCELLED: i32 = 130;

/// Let the user pick one of NAMES. With ALLOW_NEW they may type a name that
/// isn't listed. Uses fzf if installed, showing each setting's explanation as
/// they move through the list; otherwise a numbered menu.
pub fn pick(example: &Example, names: &[String], allow_new: bool) -> Result<String> {
    if names.is_empty() && !allow_new {
        return Err(exit(1, "No settings to pick from"));
    }
    if let Some(name) = pick_fzf(names, allow_new)? {
        return Ok(name);
    }
    pick_menu(example, names, allow_new)
}

/// None when fzf isn't installed.
fn pick_fzf(names: &[String], allow_new: bool) -> Result<Option<String>> {
    let exe = std::env::current_exe()?;
    let preview = format!("{} describe {{}}", sh_quote(&exe.to_string_lossy()));
    let mut cmd = Command::new("fzf");
    cmd.args(["--preview", &preview, "--preview-window", "down,5,wrap"]);
    if allow_new {
        // --print-query prints what was typed, then the match (if any)
        cmd.args(["--print-query", "--prompt", "Setting (or type a new one): "]);
    } else {
        cmd.args(["--prompt", "Setting: "]);
    }
    let mut child = match cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut stdin = child.stdin.take().expect("piped");
    stdin.write_all(names.join("\n").as_bytes())?;
    drop(stdin);
    let out = child.wait_with_output()?;
    // 1: no match (fine when typing a new name); 130: cancelled
    let ok = out.status.success() || (allow_new && out.status.code() == Some(1));
    let output = String::from_utf8(out.stdout)?;
    let name = output.lines().last().unwrap_or("").trim().to_string();
    if !ok || name.is_empty() {
        return Err(exit(CANCELLED, ""));
    }
    Ok(Some(name))
}

fn pick_menu(example: &Example, names: &[String], allow_new: bool) -> Result<String> {
    if !std::io::stdin().is_terminal() {
        return Err(exit(2, "Name required (no terminal for the menu)"));
    }
    let mut err = std::io::stderr();
    for (i, name) in names.iter().enumerate() {
        writeln!(err, "{:>3}) {name}  {}", i + 1, example.summary(name))?;
    }
    if allow_new {
        writeln!(err, "{:>3}) (new name)", names.len() + 1)?;
    }
    let choices = names.len() + usize::from(allow_new);
    loop {
        let answer = prompt("Setting: ")?;
        match answer.trim().parse::<usize>() {
            Ok(n) if (1..=names.len()).contains(&n) => return Ok(names[n - 1].clone()),
            Ok(n) if allow_new && n == choices => {
                let name = prompt("New name: ")?.trim().to_string();
                return if name.is_empty() {
                    Err(exit(CANCELLED, ""))
                } else {
                    Ok(name)
                };
            }
            _ => continue,
        }
    }
}

/// Print TEXT to stderr and read a line from stdin. End of input cancels.
fn prompt(text: &str) -> Result<String> {
    eprint!("{text}");
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line)? == 0 {
        eprintln!();
        return Err(exit(CANCELLED, ""));
    }
    Ok(line.trim_end_matches(['\n', '\r']).to_string())
}

/// Read NAME's value: from a hidden prompt, after showing its explanation,
/// or from stdin when piped (trailing newlines dropped, like `$(cat)`). Never
/// from the command line, where shell history and `ps` would show it.
pub fn read_value(name: &str, comment: &str) -> Result<String> {
    if std::io::stdin().is_terminal() {
        for line in comment.lines() {
            eprintln!("# {line}");
        }
        return rpassword::prompt_password(format!("{name}: ")).context("Couldn't read the value");
    }
    let mut value = String::new();
    std::io::stdin()
        .read_to_string(&mut value)
        .context("The value must be UTF-8 text")?;
    Ok(value.trim_end_matches('\n').to_string())
}
