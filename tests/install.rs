//! The print verb `completion`.
//!
//! It lives in the binary, so it is driven through `mnemex` itself.

use std::process::Command;

use assert_cmd::prelude::*;

fn run(args: &[&str]) -> std::process::Output {
    Command::cargo_bin("mnemex")
        .expect("binary")
        .args(args)
        .env_remove("MNEMEX_VAULT")
        .output()
        .expect("run")
}

fn stdout(out: &std::process::Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn completion_prints_each_shells_activation_snippet() {
    let cases = [
        ("bash", "source <(COMPLETE=bash mnemex)\n"),
        ("zsh", "source <(COMPLETE=zsh mnemex)\n"),
        ("fish", "COMPLETE=fish mnemex | source\n"),
        ("elvish", "eval (E:COMPLETE=elvish mnemex | slurp)\n"),
        (
            "powershell",
            "$env:COMPLETE = \"powershell\"; mnemex | Out-String | Invoke-Expression; Remove-Item Env:\\COMPLETE\n",
        ),
    ];
    for (shell, want) in cases {
        let out = run(&["completion", shell]);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(stdout(&out), want, "{shell}");
    }
}
