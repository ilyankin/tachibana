#[path = "jpdict/args.rs"]
mod args;
#[path = "jpdict/commands.rs"]
mod commands;
#[path = "jpdict/output.rs"]
mod output;

use args::{Command, Format, OutputOptions, USAGE};
use jp_dictionary::{
    Error,
    contract::{CONTRACT_SCHEMA_VERSION, ContractError},
};
use serde::Serialize;
use std::{
    env, fmt,
    io::{self, Write},
    num::ParseIntError,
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
impl From<ParseIntError> for CliError {
    fn from(error: ParseIntError) -> Self {
        Self::from(format!("invalid offset: {error}"))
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
        let args = options.extract(env::args().skip(1).collect())?;
        command_name = args.first().cloned();
        if options.help {
            match options.format {
                Format::Text => writeln!(stdout, "{USAGE}")?,
                Format::Json => {
                    serde_json::to_writer_pretty(
                        &mut stdout,
                        &serde_json::json!({
                            "schema_version": CONTRACT_SCHEMA_VERSION, "command": "help", "result": USAGE,
                        }),
                    )?;
                    writeln!(stdout)?;
                }
            }
        } else {
            let command = Command::parse(&args)?;
            let result = commands::execute(command, &mut diagnostics)?;
            output::write(&mut stdout, options.format, &result)?;
        }
        stdout.flush()?;
        Ok(())
    })();
    if !options.quiet && (result.is_ok() || options.format == Format::Text) {
        let _ = io::stderr().lock().write_all(&diagnostics);
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.code == "BrokenPipe" => ExitCode::SUCCESS,
        Err(error) => {
            let mut stderr = io::stderr().lock();
            match options.format {
                Format::Text => {
                    let _ = writeln!(stderr, "error: {error}");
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
