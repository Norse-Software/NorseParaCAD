// Drag the stair to size. Pinned as a button.
form("Stair",
    note("Everything else follows: treads, stringers, balusters, rail."),
    slider("steps", 3, 20, 1),
    slider("rise", 150, 220, 5),
    slider("going", 220, 320, 5),
    slider("width", 600, 1400, 50),
    slider("rail_height", 850, 1100, 10),
    slider("baluster_gap", 80, 150, 5),
    choice("sides", ["1", "2"]));
log("going + 2 x rise =", params.going + 2 * params.rise, "(comfortable is 600 to 650)");
