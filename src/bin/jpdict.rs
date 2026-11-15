#[path = "jpdict/args.rs"]
mod args;
#[path = "jpdict/commands.rs"]
mod commands;
#[path = "jpdict/output.rs"]
mod output;
#[path = "jpdict/terminal.rs"]
mod terminal;

use args::{Cli, Format, OutputOptions};
use clap::{Parser, error::ErrorKind};
use jp_dictionary::{
    Error,
    contract::{CONTRACT_SCHEMA_VERSION, ContractError},
};
use serde::Serialize;
use std::{
    env, fmt,
    io::{self, Write},
    process::ExitCode,
};

#[derive(Debug, Serialize)]
struct CliError {
    code: &'static str,
    message: String,
    request_id: Option<u64>,
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl From<&str> for CliError {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}
impl From<String> for CliError {
    fn from(message: String) -> Self {
        Self {
            code: "InvalidArguments",
            message,
            request_id: None,
        }
    }
}
impl From<ContractError> for CliError {
    fn from(error: ContractError) -> Self {
        Self {
            code: error.code.as_str(),
            message: error.message,
            request_id: error.request_id,
        }
    }
}
impl From<Error> for CliError {
    fn from(error: Error) -> Self {
        ContractError::from_engine(None, error).into()
    }
}
impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        let code = match error.kind() {
            io::ErrorKind::BrokenPipe => "BrokenPipe",
            io::ErrorKind::StorageFull => "DiskFull",
            _ => "Io",
        };
        Self {
            code,
            message: error.to_string(),
            request_id: None,
        }
    }
}
impl From<serde_json::Error> for CliError {
    fn from(error: serde_json::Error) -> Self {
        if let Some(kind) = error.io_error_kind() {
            return io::Error::new(kind, error).into();
        }
        Self {
            code: "CorruptData",
            message: error.to_string(),
            request_id: None,
        }
    }
}

fn main() -> ExitCode {
    let mut options = OutputOptions::default();
    let mut command_name = None;
    let mut diagnostics = Vec::new();
    let mut stdout = io::BufWriter::new(io::stdout().lock());
    let result = (|| -> Result<(), CliError> {
        let argv: Vec<_> = env::args_os().collect();
        let cli = match Cli::try_parse_from(&argv) {
            Ok(cli) => cli,
            Err(error) => {
                (options, command_name) = args::error_output(&argv);
                let kind = error.kind();
                let text = error.to_string();
                if matches!(kind, ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) {
                    match options.format {
                        Format::Text => terminal::text(&mut stdout, &text)?,
                        Format::Json => {
                            let command = if kind == ErrorKind::DisplayHelp {
                                "help"
                            } else {
                                "version"
                            };
                            serde_json::to_writer_pretty(
                                &mut stdout,
                                &serde_json::json!({
                                    "schema_version": CONTRACT_SCHEMA_VERSION, "command": command, "result": text,
                                }),
                            )?;
                            writeln!(stdout)?;
                        }
                    }
                    stdout.flush()?;
                    return Ok(());
                }
                return Err(text
                    .strip_prefix("error: ")
                    .unwrap_or(&text)
                    .to_owned()
                    .into());
            }
        };
        options = cli.output;
        let unit = cli.command.coordinate_unit();
        command_name = Some(cli.command.name().to_owned());
        let result = commands::execute(cli.command, &mut diagnostics)?;
        output::write(&mut stdout, options.format, &result, unit)?;
        stdout.flush()?;
        Ok(())
    })();
    if !options.quiet && (result.is_ok() || options.format == Format::Text) {
        let _ = terminal::text(
            &mut io::stderr().lock(),
            &String::from_utf8_lossy(&diagnostics),
        );
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.code == "BrokenPipe" => ExitCode::SUCCESS,
        Err(error) => {
            let mut stderr = io::stderr().lock();
            match options.format {
                Format::Text => {
                    let _ = terminal::text(&mut stderr, &format!("error: {error}\n"));
                }
                Format::Json => {
                    let _ = serde_json::to_writer(
                        &mut stderr,
                        &serde_json::json!({
                            "schema_version": CONTRACT_SCHEMA_VERSION, "command": command_name, "error": error,
                        }),
                    );
                    let _ = writeln!(stderr);
                }
            }
            ExitCode::FAILURE
        }
    }
}
