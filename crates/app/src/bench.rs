//! `ARIADNE_BENCH=1`: scripted benchmark. Cycles through fit/zoomed views with
//! the search off and on, averages frame stats and prints them to stderr.

const WARMUP: u32 = 40;
const FRAMES: u32 = 240;

/// (label, fit the whole tree, search query)
const PHASES: &[(&str, bool, &str)] = &[
    ("fit,    search off", true, ""),
    ("fit,    search 'cold' + fade", true, "cold"),
    ("zoomed, search off", false, ""),
    ("zoomed, search 'cold' + fade", false, "cold"),
];

pub struct Bench {
    phase: usize,
    frame: u32,
    sum: [f64; 3],
    last: Option<web_time::Instant>,
}

/// What the app should do this frame.
pub enum Step {
    /// Set up a phase: fit or zoom, and the search query.
    Begin { fit: bool, query: &'static str },
    Continue,
    Done,
}

impl Bench {
    pub fn from_env() -> Option<Self> {
        std::env::var_os("ARIADNE_BENCH").map(|_| Self { phase: 0, frame: 0, sum: [0.0; 3], last: None })
    }

    /// Call once per frame with (frame cpu ms, tree paint ms).
    pub fn tick(&mut self, cpu_ms: f32, tree_ms: f32) -> Step {
        let now = web_time::Instant::now();
        let dt = self.last.replace(now).map_or(0.0, |t| now.duration_since(t).as_secs_f64() * 1000.0);
        if self.phase >= PHASES.len() {
            return Step::Done;
        }
        let f = self.frame;
        self.frame += 1;
        if f == 0 {
            let (_, fit, query) = PHASES[self.phase];
            return Step::Begin { fit, query };
        }
        if f > WARMUP {
            self.sum[0] += dt;
            self.sum[1] += f64::from(cpu_ms);
            self.sum[2] += f64::from(tree_ms);
        }
        if f == WARMUP + FRAMES {
            let n = f64::from(FRAMES);
            eprintln!(
                "bench {:<30} {:6.1} FPS  frame cpu {:5.2} ms  tree paint {:5.2} ms",
                PHASES[self.phase].0,
                1000.0 / (self.sum[0] / n),
                self.sum[1] / n,
                self.sum[2] / n
            );
            self.phase += 1;
            self.frame = 0;
            self.sum = [0.0; 3];
        }
        Step::Continue
    }
}
