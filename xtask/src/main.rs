//! Stargate developer tools. Run `cargo xtask help`.

mod abi;
mod bench;
mod fixture;
mod measure;
mod package;
mod render;

use std::collections::HashMap;

/// Minimal `--key value` / `--flag` argument parser.
pub struct Args {
    values: HashMap<String, String>,
    flags: Vec<String>,
}

impl Args {
    fn parse(raw: &[String]) -> Result<Args, String> {
        let mut values = HashMap::new();
        let mut flags = Vec::new();
        let mut i = 0;
        while i < raw.len() {
            let a = &raw[i];
            let Some(key) = a.strip_prefix("--") else { return Err(format!("unexpected argument `{a}`")) };
            if i + 1 < raw.len() && !raw[i + 1].starts_with("--") {
                values.insert(key.to_owned(), raw[i + 1].clone());
                i += 2;
            } else {
                flags.push(key.to_owned());
                i += 1;
            }
        }
        Ok(Args { values, flags })
    }

    pub fn get(&self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }

    pub fn req(&self, key: &str) -> Result<String, String> {
        self.get(key).ok_or_else(|| format!("--{key} is required"))
    }

    pub fn flag(&self, key: &str) -> bool {
        self.flags.iter().any(|f| f == key)
    }

    pub fn num<T: std::str::FromStr>(&self, key: &str, default: T) -> Result<T, String> {
        match self.get(key) {
            Some(v) => v.parse().map_err(|_| format!("--{key} {v}: not a valid number")),
            None => Ok(default),
        }
    }
}

const HELP: &str = "cargo xtask <command> [options]

  fixture --out <file.wav> --kind <kind> [--seconds 10] [--rate 48000]
          kinds: sine chord drone tail noise dual-band bursts sweep silence cluster
  render --input <file.wav> --out <dir> [--preset NAME | --state FILE] [--scene N --variant N]
         [--fps 30] [--width 1280] [--height 720] [--seconds 10] [--quality low|medium|high]
         [--max-bytes N] [--overwrite]
  visual-smoke [--all-scenes] [--out artifacts/visual-smoke] [--width 640] [--height 360] [--seconds 3]
  gpu-smoke [--scene N]  every engine (or engine N) compiled and rendered once, with first-frame and warm times
               (SG_REQUIRE_GPU=1 makes a missing adapter a failure)
  still --scene N [--variant N] [--seconds 3] [--audio KIND] [--out FILE] [--<control> VALUE]
  package [--target TRIPLE] [--out dist] [--no-build]
  install --from <package dir> [--clap-dir DIR] [--vst3-dir DIR]
  abi-smoke [--package DIR | --clap FILE --vst3 BUNDLE] [--expect-version X.Y.Z]
  bench [--width 1280] [--height 720] [--frames 30] [--tier low|medium|high] [--out artifacts/bench]
  soak [--minutes 30] [--out artifacts/soak]
  co-measure [--presets \"A,B\"] [--out artifacts/co-measure.json] [--width 192] [--height 108] [--no-latency]
             paired matched-time renders of musical fixtures: colour/structure response, latency
";

fn run(cmd: &str, args: &Args) -> Result<(), String> {
    match cmd {
        "fixture" => {
            let out = std::path::PathBuf::from(args.req("out")?);
            let kind = args.req("kind")?;
            let seconds: f64 = args.num("seconds", 10.0)?;
            let rate: u32 = args.num("rate", 48_000)?;
            if !(seconds > 0.0 && seconds <= 600.0) {
                return Err("--seconds must be in (0, 600]".into());
            }
            let (l, r) = fixture::synth(&kind, seconds, rate)?;
            if let Some(dir) = out.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            fixture::write_wav(&out, rate, &l, &r)?;
            println!("wrote {} ({kind}, {seconds} s, {rate} Hz, 32-bit float stereo)", out.display());
            Ok(())
        }
        "render" => render::render_cmd(args),
        "visual-smoke" => render::visual_smoke(args),
        "gpu-smoke" => render::gpu_smoke(args),
        "still" => render::still(args),
        "package" => package::package(args),
        "install" => package::install(args),
        "abi-smoke" => abi::smoke(args),
        "bench" => bench::bench(args),
        "soak" => bench::soak(args),
        "co-measure" => measure::co_measure(args),
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown command `{other}`\n\n{HELP}")),
    }
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = raw.split_first() else {
        print!("{HELP}");
        std::process::exit(2);
    };
    let result = Args::parse(rest).and_then(|a| run(cmd, &a));
    if let Err(e) = result {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
