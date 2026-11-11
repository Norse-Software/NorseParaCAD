// Keep the stair comfortable: runs whenever a size changes.
// the old carpenter's rule: two rises and a going make one stride
let stride = params.going + 2 * params.rise;
if stride < 600 || stride > 650 {
    log("stride is", stride, "mm; 600 to 650 is comfortable");
}
props.Description = "Stair, %d steps, %d rise, %d going" % [params.steps, params.rise, params.going];
