//! Tells whether servers in one working folder were started by the same command.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::Path;

const PORT_OPTIONS: [&str; 5] = [
    "--port",
    "-p",
    "--inspect",
    "--inspect-brk",
    "--inspect-port",
];

/// The arguments that tell one server of `cwd` from another: ports are left out, and an installed
/// tool goes by its name wherever it was started from. `folder_ports` are the ports the folder's
/// Leftovers listen on. `None` when the command line is unreadable or holds nothing but ports.
///
/// Goal: when in doubt two commands stay different, since a Sweep stops all but one of the
/// servers that share a command.
pub fn comparable_command(
    command_line: &str,
    cwd: &str,
    folder_ports: &BTreeSet<u16>,
) -> Option<Vec<String>> {
    let mut arguments = command_line.split_whitespace().enumerate().peekable();
    let mut comparable = Vec::new();
    while let Some((position, argument)) = arguments.next() {
        let is_port_option = PORT_OPTIONS.contains(&argument)
            && arguments.next_if(|(_, value)| is_port(value)).is_some();
        if is_port_option || is_port_assignment(argument) {
            continue;
        }
        let argument = without_listened_port(argument, folder_ports);
        if !argument.is_empty() {
            comparable.push(comparable_argument(argument, cwd, position == 0));
        }
    }
    (!comparable.is_empty()).then_some(comparable)
}

/// `5173`, or an address with a port such as `127.0.0.1:9229`.
fn is_port(value: &str) -> bool {
    let port = value.rsplit_once(':').map_or(value, |(_, port)| port);
    port.parse::<u16>().is_ok()
}

fn is_port_assignment(argument: &str) -> bool {
    argument
        .split_once('=')
        .is_some_and(|(option, value)| PORT_OPTIONS.contains(&option) && is_port(value))
}

/// `8000` becomes empty and `0.0.0.0:8787` becomes `0.0.0.0` when the folder listens on that port.
/// A URL stays whole: it names a server this one talks to, not the port it was given.
fn without_listened_port<'a>(argument: &'a str, folder_ports: &BTreeSet<u16>) -> &'a str {
    if is_url(argument) {
        return argument;
    }
    let (address, port) = argument.rsplit_once(':').unwrap_or(("", argument));
    let is_listened = port
        .parse::<u16>()
        .is_ok_and(|port| folder_ports.contains(&port));
    if is_listened { address } else { argument }
}

fn is_url(argument: &str) -> bool {
    argument.contains("://")
}

/// The project's own files keep their folders and extensions, so `web/server.ts` and
/// `api/server.ts` stay two servers. An option written with its value stays as it is, since
/// working out its path could drop the option's name.
fn comparable_argument(argument: &str, cwd: &str, is_program: bool) -> String {
    if !argument.contains('/') || argument.starts_with('-') || is_url(argument) {
        return argument.to_string();
    }
    let segments = resolve_segments(argument, cwd);
    let folder = resolve_segments(cwd, "/");
    let inside = segments.strip_prefix(&folder[..]);
    let is_installed = inside.is_none_or(|inside| inside.contains(&"node_modules"));
    if let Some(tool) = installed_tool(&segments).filter(|_| is_installed) {
        return tool.to_string();
    }
    if let Some(inside) = inside {
        return inside.join("/");
    }
    match segments.as_slice() {
        // `/usr/local/bin/node` and a `node` found on the PATH are the same program.
        [.., "bin", program] if is_program && argument.starts_with('/') => (*program).to_string(),
        _ => format!("/{}", segments.join("/")),
    }
}

/// The folders and file name of the absolute path, with `.` and `..` worked out.
fn resolve_segments<'a>(path: &'a str, cwd: &'a str) -> Vec<&'a str> {
    let base = if path.starts_with('/') { "" } else { cwd };
    let mut segments = Vec::new();
    for segment in base.split('/').chain(path.split('/')) {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    segments
}

/// `vite` for both `node_modules/.bin/vite` and the `vite/bin/vite.js` it leads to.
fn installed_tool<'a>(segments: &[&'a str]) -> Option<&'a str> {
    match segments {
        [.., ".bin", file] => Some(without_extension(file)),
        [.., package, "bin", file] if *package == without_extension(file) => Some(*package),
        _ => None,
    }
}

fn without_extension(file: &str) -> &str {
    Path::new(file)
        .file_stem()
        .and_then(OsStr::to_str)
        .unwrap_or(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &str = "/Users/me/dev/web";

    fn compare(command_line: &str, folder_ports: &[u16]) -> Option<Vec<String>> {
        let folder_ports = folder_ports.iter().copied().collect();
        comparable_command(command_line, PROJECT, &folder_ports)
    }

    fn assert_same(left: &str, right: &str, folder_ports: &[u16]) {
        let command = compare(left, folder_ports);
        assert!(command.is_some());
        assert_eq!(command, compare(right, folder_ports));
    }

    fn assert_different(left: &str, right: &str, folder_ports: &[u16]) {
        assert_ne!(compare(left, folder_ports), compare(right, folder_ports));
    }

    #[test]
    fn has_nothing_to_compare_without_a_readable_command() {
        assert_eq!(compare("", &[]), None);
        assert_eq!(compare("8000", &[8000]), None);
    }

    mod ports {
        use super::*;

        #[test]
        fn leaves_out_a_port_option_with_its_value() {
            assert_same("node vite", "node vite --port 5174", &[]);
            assert_same("node vite --port=5173", "node vite -p 5174", &[]);
            assert_same(
                "node --inspect=9229 server.js",
                "node --inspect=127.0.0.1:9230 server.js",
                &[],
            );
        }

        #[test]
        fn keeps_the_value_of_a_port_option_that_is_no_port() {
            assert_different("cargo run -p web", "cargo run -p api", &[]);
        }

        #[test]
        fn leaves_out_a_positional_port_the_folder_listens_on() {
            let folder_ports = [8000, 8001];

            assert_same(
                "python3 -m http.server 8000",
                "python3 -m http.server 8001",
                &folder_ports,
            );
            assert_same(
                "workerd serve --socket-addr=entry=0.0.0.0:8000",
                "workerd serve --socket-addr=entry=0.0.0.0:8001",
                &folder_ports,
            );
        }

        #[test]
        fn keeps_a_number_nothing_in_the_folder_listens_on() {
            assert_different("node worker.js 1", "node worker.js 2", &[8000]);
        }

        #[test]
        fn keeps_the_port_of_a_url_the_server_talks_to() {
            assert_different(
                "node proxy.js --target http://localhost:3001",
                "node proxy.js --target http://localhost:3002",
                &[3001, 3002],
            );
        }
    }

    mod paths {
        use super::*;

        #[test]
        fn names_an_installed_tool_the_same_wherever_it_was_started_from() {
            for command in [
                "node /Users/me/dev/web/node_modules/.bin/vite",
                "node /Users/me/dev/web/node_modules/.bin/../vite/bin/vite.js",
                "node /abs/vite/bin/vite.js",
                "/usr/local/bin/node ./node_modules/.bin/vite",
            ] {
                assert_same("node ./node_modules/.bin/vite", command, &[]);
            }
        }

        #[test]
        fn matches_a_project_file_given_relative_or_absolute() {
            assert_same("node server.js", "node ./server.js", &[]);
            assert_same("node server.js", "node /Users/me/dev/web/server.js", &[]);
        }

        #[test]
        fn tells_project_files_of_the_same_name_apart() {
            assert_different("tsx web/server.ts", "tsx api/server.ts", &[]);
            assert_different("node web/bin/start.js", "node api/bin/start.js", &[]);
            assert_different("./web/bin/server", "./api/bin/server", &[]);
            assert_different(
                "node web/server/bin/server.js",
                "node api/server/bin/server.js",
                &[],
            );
        }

        #[test]
        fn keeps_the_name_of_an_option_whose_value_is_a_path() {
            assert_different("serve --web=./../app", "serve --api=./../app", &[]);
        }
    }

    #[test]
    fn tells_other_arguments_apart() {
        assert_different(
            "node ./node_modules/.bin/vite",
            "node ./node_modules/.bin/vite --config vite.admin.config.ts",
            &[],
        );
    }
}
