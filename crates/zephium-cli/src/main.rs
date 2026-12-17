mod args;
mod browser;
mod control;
mod dates;
mod error;
mod identity;
mod render;
mod request;
mod session;
mod terminal;
mod workspace;

use std::{
    io::{self, Write},
    process::ExitCode,
};

use clap::{CommandFactory, FromArgMatches};
use jiff::{Timestamp, Zoned};

use args::{Channel, Cli, Command};
use control::Connection;
use error::Failure;
use request::Request;
use session::Output;

fn main() -> ExitCode {
    let name = Channel::built().command();
    let matches = Cli::command().name(name).bin_name(name).get_matches();
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    let json_browser = cli.json && cli.command.as_ref().is_some_and(Command::is_browser);

    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if error.code != 0 {
                let mut stderr = io::stderr().lock();
                if let Some(reason) = error.wire.as_ref().filter(|_| json_browser) {
                    let _ = render::json(&reason.reply(None)["error"]["data"], &mut stderr);
                } else {
                    let _ = error.write(&mut stderr);
                }
            }
            ExitCode::from(error.code)
        }
    }
}

fn run(cli: Cli) -> Result<(), Failure> {
    let identity = identity::target(cli.channel, std::env::current_exe).map_err(|_| {
        Failure::new(
            4,
            "Could not identify this Zephium installation. Supply --channel explicitly.",
        )
    })?;
    let channel = if identity == zephium_control::transport::Identity::DEV {
        Channel::Dev
    } else {
        Channel::Stable
    };
    if let Some(Command::Completions { shell }) = cli.command {
        io::stdout()
            .lock()
            .write_all(&args::completions(shell, channel))?;
        return Ok(());
    }
    if let Some(Command::Skill { install }) = cli.command {
        let content = browser::skill(channel);
        if let Some(client) = install {
            let path = browser::install_skill(&std::env::current_dir()?, client, &content)?;
            writeln!(io::stdout().lock(), "{}", path.display())?;
        } else {
            io::stdout().lock().write_all(content.as_bytes())?;
        }
        return Ok(());
    }

    let explicit_grant = match &cli.command {
        Some(Command::Mcp { grant }) => grant.clone(),
        _ => None,
    };
    let grant = session::grant(explicit_grant, std::env::var_os("ZEPHIUM_GRANT"));
    if grant
        .as_deref()
        .is_some_and(|path| path.as_os_str().is_empty())
    {
        return Err(Failure::new(
            4,
            "The session grant path is empty. Use a grant issued by Zephium.",
        ));
    }
    let connection = Connection {
        identity,
        profile: cli.profile,
        grant,
    };
    if matches!(cli.command, Some(Command::Mcp { .. })) {
        return connection.mcp();
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|_| Failure::new(1, "Could not start the command. Try again."))?;

    let now = Timestamp::now();
    let today = Zoned::new(now, jiff::tz::TimeZone::system()).date();
    let request = request::prepare(cli.command, cli.selected_area, &mut io::stdin().lock())?;
    let output = Output {
        json: cli.json,
        quiet: cli.quiet,
        human: render::Human {
            width: terminal::width(),
            color: !cli.json && !cli.quiet && terminal::color(cli.no_color),
            today,
            now,
        },
    };
    let mut out = io::stdout().lock();
    if let Request::Open(target) = request {
        let result = runtime.block_on(connection.open(target))?;
        return output.write("open", &result, &mut out);
    }

    runtime.block_on(async {
        let mut progress = io::stderr().lock();
        let mut client = connection
            .connect(|| {
                if !output.quiet {
                    let _ = writeln!(progress, "Allow the command line in Zephium…");
                }
            })
            .await?;
        session::run(&mut client, request, &output, &mut out, &mut progress).await
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completions_include_public_commands_for_each_shell() {
        for shell in [
            args::CompletionShell::Bash,
            args::CompletionShell::Zsh,
            args::CompletionShell::Fish,
            args::CompletionShell::PowerShell,
        ] {
            let script = String::from_utf8(args::completions(shell, Channel::Dev)).unwrap();
            for item in ["zephium-dev", "tasks", "completions"] {
                assert!(script.contains(item), "{shell:?} missing {item}");
            }
        }
    }
}
