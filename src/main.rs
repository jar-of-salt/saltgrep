use saltgrep::compile::compile;
use saltgrep::matcher::Matcher;
use std::env::args_os;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::io::Write;
use termcolor::{Color, ColorChoice, ColorSpec, StandardStream, WriteColor};

// const APPLICATION_NAME: &str = "saltgrep";

// TODO: help etc; input flags parser
// pattern.to_str().ok_or_else(|| {
//         let valid_up_to = pattern
//             .to_string_lossy()
//             .find('\u{FFFD}')
//             .expect("a Unicode replacement codepoint for invalid UTF-8");
//         InvalidPatternError { original: escape_os(pattern), valid_up_to }
//     })

pub fn main() -> Result<(), io::Error> {
    let args: Vec<OsString> = args_os().collect();
    // TODO: implement flags + parsing
    // -h  -> help
    //
    // TODO: make search recursive by default
    // TODO: support multi file input when a glob is supplied

    let pattern_os_string = &args[1];
    let pattern = pattern_os_string.to_str().ok_or_else(|| {
        let valid_up_to = pattern_os_string
            .to_string_lossy()
            .find('\u{FFFD}')
            .expect("a Unicode replacement codepoint for invalid UTF-8");
        io::Error::new(
            io::ErrorKind::Other,
            format!("Bad unicode pattern at {}", valid_up_to),
        )
    })?;
    let file_paths = &args[2..];

    // let contents = fs::read_to_string(file_path).expect("File failed to read");
    // println!("lib: {}", contents);

    let searcher = compile(pattern)?;

    let mut stdout = StandardStream::stdout(ColorChoice::Auto);
    // ... write to stdout

    let print_file_path = file_paths.len() != 1;

    for file_path in file_paths {
        let mut printed_file = !print_file_path;
        let contents = fs::read_to_string(file_path).expect("saltgrep:");
        contents
            .lines()
            .enumerate()
            .map(|(idx, line)| {
                let mut curr_at = 0;
                let mut found_a_match = false;
                let mut wrote_line_idx = false;
                searcher.try_find_iter_at(line, curr_at, |found| {
                    if !printed_file {
                        stdout.set_color(ColorSpec::new().set_fg(Some(Color::Magenta)))?;
                        writeln!(&mut stdout, "{}", file_path.to_string_lossy())?;
                        stdout.reset()?;
                        printed_file = true;
                    }
                    if !wrote_line_idx {
                        stdout.set_color(ColorSpec::new().set_fg(Some(Color::Green)))?;
                        write!(&mut stdout, "{}:", idx)?;
                        stdout.reset()?;
                        wrote_line_idx = true;
                    }
                    write!(&mut stdout, "{}", &line[curr_at..found.start])?;
                    stdout.set_color(ColorSpec::new().set_fg(Some(Color::Red)))?;
                    write!(&mut stdout, "{}", found.substr(line))?;
                    stdout.reset()?;
                    found_a_match = true;
                    curr_at = found.end;
                    Ok::<bool, io::Error>(true)
                })?;
                if found_a_match {
                    writeln!(&mut stdout, "{}", &line[curr_at..line.len()])?;
                }
                Ok::<(), io::Error>(())
            })
            .count();
    }

    Ok(())
}
