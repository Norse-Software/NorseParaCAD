// Bracket proportions. Pinned as a button.
if !("length" in params) {
    params["length"] = 120;
}
if !("thickness" in params) {
    params["thickness"] = 6;
}

form("Bracket",
    note("The gusset appears once the bracket is long enough to need it."),
    slider("length", 60, 300, 10),
    slider("thickness", 3, 12, 1),
    choice("material", ["Steel, Mild", "Aluminium 6061"]));

params["height"] = params["length"] * 0.6;
params["hole"] = params["thickness"] * 1.5;

if "Gusset" in features {
    features.suppress("Gusset", params["length"] < 120.0);
}

props.PartNumber = "BR-%d-%d" % [params["length"], params["thickness"]];
log("%.0f x %.0f, %.0f thick" % [params["length"], params["height"], params["thickness"]]);
