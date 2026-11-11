// Newels, balusters and a swept handrail, on one side or both.
let n = params.steps.to_int();
let rise = params.rise;
let going = params.going;
let H = params.rail_height;
let gap = params.baluster_gap;
let r_rail = 25.0;
let r_bal = 9.0;
let post = 80.0;
let top = n * rise;                       // the last tread, where the rail levels

// height of the nosing line at x
fn pitch(x, rise, going) {
    rise + x * rise / going
}

// height of the handrail's centre: up the pitch, then level
fn rail(x, rise, going, top, H) {
    min(pitch(x, rise, going), top) + H
}

let first = going * 0.35;                 // bottom newel, on the first tread
let last = (n - 1) * going + going * 0.6; // top newel, on the last one
let sides = if params.sides < 2.0 { [params.width - 45] } else { [45, params.width - 45] };

let parts = [];
for y in sides {
    // newel posts stand on their treads and finish just above the rail
    for p in [[first, 0], [last, n - 1]] {
        let x = p[0];
        let foot = (p[1] + 1) * rise;
        parts.push(box(post, post, rail(x, rise, going, top, H) + 60 - foot)
            .move(x - post / 2, y - post / 2, foot)
            .fillet(4));
    }

    // balusters: as many per tread as it takes to keep under the gap, each buried in the rail
    // so none of them stops short of it
    let per = max(1, ceil(going / gap).to_int());
    let count = 0;
    for i in 0..n {
        for k in 0..per {
            let x = i * going + (k + 0.5) * going / per;
            if x < first + post / 2 + gap / 2 || x > last - post / 2 - gap / 2 {
                continue;
            }
            parts.push(rod([x, y, (i + 1) * rise], [x, y, rail(x, rise, going, top, H)], r_bal));
            count += 1;
        }
    }

    // the handrail runs newel to newel: up the pitch, a rounded bend at the last nosing, then
    // level into the top post
    let corner = (n - 1) * going;
    parts.push(circle(r_rail).sweep(path(
        [[first, y, rail(first, rise, going, top, H)], [corner, y, top + H], [last, y, top + H]],
        120)));
    log("side at y =", round_even(y), ":", count, "balusters");
}

result(union(parts));
