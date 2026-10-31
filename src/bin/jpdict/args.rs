use super::CliError;
use jp_dictionary::contract::CoordinateUnit;

pub const USAGE: &str = "usage: jpdict [--format text|json] [--quiet] <command>\n\
       jpdict import <dictionary.zip> <store> [--replace <dictionary-id>]\n\
       jpdict lookup <store> <word> [word ...]\n\
       jpdict search <store> [--frequency <frequency.zip>] <word> [word ...]\n\
       jpdict search-at <store> [--utf16] [--diverse-spans] [--frequency <frequency.zip>] [--context <system.dic>] <offset> <text>\n\
       jpdict resolve <store> <word> [word ...]\n\
       jpdict at <store> [--utf16] <offset> <text>\n\
       jpdict list <store>\n\
       jpdict eval <store> <dataset.jsonl> [--output <report.json>] [--frequency <frequency.zip>]\n\n\
Global options may precede or follow the command. Use -- before literal arguments that match global options.";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Text,
    Json,
}

#[derive(Default)]
pub struct OutputOptions {
    pub format: Format,
    pub quiet: bool,
    pub help: bool,
}

impl OutputOptions {
    pub fn extract(&mut self, args: Vec<String>) -> Result<Vec<String>, CliError> {
        let mut remaining = Vec::new();
        let mut args = args.into_iter();
        let mut format_seen = false;
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--" => {
                    remaining.extend(args);
                    break;
                }
                "--format" => {
                    let value = args.next().ok_or("--format requires text or json")?;
                    self.set_format(&value, &mut format_seen)?;
                }
                "--quiet" | "-q" => self.quiet = true,
                "--help" | "-h" => self.help = true,
                _ if arg.starts_with("--format=") => {
                    self.set_format(&arg["--format=".len()..], &mut format_seen)?;
                }
                _ => remaining.push(arg),
            }
        }
        Ok(remaining)
    }

    fn set_format(&mut self, value: &str, seen: &mut bool) -> Result<(), CliError> {
        if *seen {
            return Err("--format may only be specified once".into());
        }
        self.format = match value {
            "text" => Format::Text,
            "json" => Format::Json,
            _ => return Err("--format expects text or json".into()),
        };
        *seen = true;
        Ok(())
    }
}

pub enum Command {
    Import {
        archive: String,
        store: String,
        replace: Option<String>,
    },
    Lookup {
        store: String,
        words: Vec<String>,
    },
    Search {
        store: String,
        words: Vec<String>,
        frequency: Option<String>,
    },
    SearchAt {
        store: String,
        text: String,
        position: u32,
        options: PositionOptions,
    },
    Resolve {
        store: String,
        words: Vec<String>,
    },
    At {
        store: String,
        text: String,
        position: u32,
        unit: CoordinateUnit,
    },
    List {
        store: String,
    },
    Eval {
        store: String,
        dataset: String,
        output: Option<String>,
        frequency: Option<String>,
    },
}

#[derive(Default)]
pub struct PositionOptions {
    pub utf16: bool,
    pub diversify_spans: bool,
    pub frequency: Option<String>,
    pub context: Option<String>,
}

impl PositionOptions {
    pub fn unit(&self) -> CoordinateUnit {
        if self.utf16 {
            CoordinateUnit::Utf16CodeUnits
        } else {
            CoordinateUnit::Utf8Bytes
        }
    }
}

impl Command {
    pub fn parse(args: &[String]) -> Result<Self, CliError> {
        let get = |index| {
            args.get(index)
                .cloned()
                .ok_or_else(|| CliError::from(USAGE))
        };
        let command = args.first().map(String::as_str).ok_or(USAGE)?;
        let store = get(1)?;
        Ok(match command {
            "import" if args.len() == 3 || (args.len() == 5 && args[3] == "--replace") => {
                Self::Import {
                    archive: store,
                    store: get(2)?,
                    replace: args.get(4).cloned(),
                }
            }
            "lookup" | "resolve" if args.len() >= 3 => {
                let words = args[2..].to_vec();
                if command == "lookup" {
                    Self::Lookup { store, words }
                } else {
                    Self::Resolve { store, words }
                }
            }
            "search" if args.len() >= 3 => {
                let (frequency, start) = if args[2] == "--frequency" {
                    if args.len() < 5 {
                        return Err(
                            "search --frequency requires a ZIP and at least one query".into()
                        );
                    }
                    (Some(get(3)?), 4)
                } else {
                    (None, 2)
                };
                Self::Search {
                    store,
                    words: args[start..].to_vec(),
                    frequency,
                }
            }
            "search-at" if args.len() >= 4 => {
                let mut options = PositionOptions::default();
                let mut i = 2;
                while let Some(flag) = args.get(i) {
                    match flag.as_str() {
                        "--utf16" if !options.utf16 => options.utf16 = true,
                        "--diverse-spans" if !options.diversify_spans => {
                            options.diversify_spans = true
                        }
                        "--frequency" if options.frequency.is_none() => {
                            i += 1;
                            options.frequency = Some(get(i)?);
                        }
                        "--context" if options.context.is_none() => {
                            i += 1;
                            options.context = Some(get(i)?);
                        }
                        _ => break,
                    }
                    i += 1;
                }
                if args.len() != i + 2 {
                    return Err("search-at expects options followed by offset and text".into());
                }
                Self::SearchAt {
                    store,
                    position: args[i].parse()?,
                    text: get(i + 1)?,
                    options,
                }
            }
            "at" if args.len() == 4 || (args.len() == 5 && args[2] == "--utf16") => {
                let utf16 = args.len() == 5;
                let start = if utf16 { 3 } else { 2 };
                Self::At {
                    store,
                    position: args[start].parse()?,
                    text: get(start + 1)?,
                    unit: if utf16 {
                        CoordinateUnit::Utf16CodeUnits
                    } else {
                        CoordinateUnit::Utf8Bytes
                    },
                }
            }
            "list" if args.len() == 2 => Self::List { store },
            "eval" if args.len() >= 3 => {
                let mut output = None;
                let mut frequency = None;
                let mut i = 3;
                while i < args.len() {
                    let value = get(i + 1)?;
                    match args[i].as_str() {
                        "--output" if output.is_none() => output = Some(value),
                        "--frequency" if frequency.is_none() => frequency = Some(value),
                        _ => {
                            return Err(
                                format!("unknown or duplicate eval option: {}", args[i]).into()
                            );
                        }
                    }
                    i += 2;
                }
                Self::Eval {
                    store,
                    dataset: get(2)?,
                    output,
                    frequency,
                }
            }
            _ => return Err(USAGE.into()),
        })
    }
}
