// Treads and two stringers.
let n = params.steps.to_int();
let rise = params.rise;
let going = params.going;
let width = params.width;
let t = params.tread;

// height of the nosing line at x
fn pitch(x, rise, going) {
    rise + x * rise / going
}

let parts = [];
for i in 0..n {
    // each tread sits on its riser height, with a 25 mm nosing
    parts.push(box(going + 25, width, t).move(i * going - 25, 0, (i + 1) * rise - t));
}

// stringers run under the tread ends, cut level with the floor
let run = n * going;
for y in [-20, width + 20] {
    let s = beam([-going, y, pitch(-going, rise, going) - 150], [run, y, pitch(run, rise, going) - 150], 40, 260);
    parts.push(s - box(run + 2 * going, 200, 1000).move(-2 * going, y - 100, -1000));
}

result(union(parts));
log(n, "steps,", round_even(n * rise), "mm up,", round_even(run), "mm along");
