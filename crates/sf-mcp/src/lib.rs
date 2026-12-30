//! The MCP server: every command in the registry is a tool.
//!
//! The tools are not written here. They are read from the command registry each
//! time a client asks, so a command a module adds is a tool at once, with the
//! description and input schema the command carries, and a module that is
//! switched off is gone from the list. Tool names are the command names with the
//! dot changed to an underscore (`feature.add_extrude` is `feature_add_extrude`),
//! since not every client takes dots in names.
//!
//! A client is shown the short list (`short`) unless every command was asked for (`--all-tools`);
//! a command that is not on the list can be called all the same.
//!
//! The session lives on its own thread (see `sf_core::host`); this crate only
//! passes JSON between the client and it.

pub mod gate;
pub mod local;
pub mod short;

use std::sync::Arc;

use rmcp::ErrorData as McpError;
use rmcp::RoleServer;
use rmcp::ServerHandler;
use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeResult, ListToolsResult, PaginatedRequestParams, ProgressNotificationParam,
    ServerCapabilities, Tool, ToolAnnotations,
};
use rmcp::service::RequestContext;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::host::SessionHost;
use sf_core::session::Session;

/// What the client is told about how to work.
pub const INSTRUCTIONS: &str = "\
Norse ParaCAD is parametric 3D CAD. Every tool is one command; each returns JSON with `ok`, a `result` and `warnings`, or an `error` with a `code`, a `message` and a `hint` that says what to try.

Working with a part:
1. `part_new` makes an empty part (or `document_open` opens a file). Lengths are in millimetres, angles in degrees.
2. Add features in order with the `feature_add_…` tools. Each answer says whether the feature built (`built`) and gives the part's bodies with volume, area, centre of mass and box. A feature that does not build is still added; its `error` says why. Fix it with `feature_update`, or take it away with `feature_remove`.
3. Fields that are lengths or angles take a number or an expression over parameters, such as `\"width / 2\"`. Make parameters with `param_set`; changing one rebuilds the part.
4. A sketch feature holds profiles. `part_regions` lists the closed regions of a sketch with numbers; give those numbers as `regions` to extrude, revolve or sweep.
5. `part_rebuild` reports every feature's status; `part_measure` gives volume, area, mass and box.
6. Look at what you make. `sketch_render` draws a sketch with the numbers of its points (blue), curves (green) and closed regions (orange) for the other tools to use, and `view_render` draws the part as a picture from a standard view or an angle, with sections to see inside. Check a sketch before extruding it and the part after each feature that matters.
7. To round, cut or hollow, point at edges and faces. `model_edges` and `model_faces` list them with numbers, size, place and direction, and take filters (`where`); `view_render` with `label_edges` or `label_faces` writes their numbers in the picture. `feature_add_fillet`, `feature_add_chamfer` and `feature_add_shell` take `edges` or `faces` as `{\"index\": n}`, `{\"near\": [x, y, z]}` or `{\"where\": {…}}`, read against the part as it is just before the new feature. What you point at is remembered by what it is like, not by its number, so it is found again when earlier features change the part.
8. To work on a face, `sketch_new` takes `face` (the same ways of pointing; the sketch looks at the face from outside, so a boss grows out), `feature_add_workplane` takes `face`, and `feature_add_extrude` can end on a face: `extent` `to_face` with `end_face`, or `between` with `start_face` and `end_face`. They follow the face when the part changes.
9. To draw a profile round something that exists, `sketch_project_edges` projects edges of the part onto a sketch as pinned geometry that moves with the part. `sketch_info` lists these `projections`, and a `stale` one could not follow a change and was left where it was.
10. An assembly holds parts from files, not copies. `assembly_new`, then `assembly_place` for each part (the first is grounded, held where it is; the rest are free), then `assembly_constrain` to hold a face or edge of one to a face or edge of another: `mate` (faces towards each other, or axes collinear), `flush`, `angle`, `tangent`, `insert` (a bolt in a hole). Pick each side as for a part (`face`/`edge` with `index`, `near` or `where`), on that component's own model; the second component moves, and the answer says where everything is and whether it could be satisfied. `assembly_info` lists components and constraints, `assembly_render` draws it with each component in its own colour, `assembly_bom`, `assembly_measure` and `assembly_interference` count, weigh and find overlaps. Change a part's file and the assembly follows the next time you ask (`assembly_info`). The assembly has parameters of its own (`param_set` on it, used in constraint offsets), and may be saved in any folder: its links to the parts are carried along.
11. To cut flat parts from sheet stock, `cam_new`, then `cam_set_sheet` (width, height, thickness, clamp margin) and `cam_set_tool` (diameter, lead length), then `cam_add_part` for each part file (a part with a flat face; it is laid out on the first free spot, and the face that lies on the sheet is found, or pointed at with `cam_set_cut_face`). `cam_info` lists the parts, their loops (`outer`, `hole@x,y`) and the side each is cut (`cam_set_side`), and every cut in the order it is made, with warnings for parts that overlap, hang over the edge or the clamp margin, or are the wrong thickness; `cam_render` draws the sheet from above. `cam_move_part` and `cam_arrange` place parts. `cam_export_dxf` writes the tool's centre line in cutting order (holes first) and refuses a sheet with a cut that failed unless `force`. `dxf_export_face` and `dxf_export_sketch` write a flat face or a sketch of a part. Change a part's file and the sheet follows the next time you ask. To machine a part itself (milling and drilling), `cam_setup` sets the work offset (G54 to G59), where zero is, the stock round the part, the safe heights and the material; `cam_add_tool` puts tools in the part (`cam_tool_library` lists them); `cam_add_operation` adds `face`, `pocket`, `adaptive` (a pocket cleared with an even load: the sideways cut never passes `stepover`), `contour` and `trace` (each with `entry` plunge, helix or ramp; instead of a `sketch` they take `faces`, flat faces of the part pointed at like `model_faces` does, whose outlines are the shape), `drill`, `parallel`, `waterline` (rings round the whole part at each level; `scallop` can set the stepdown) or `trochoidal` (a slot `slot_width` wide along a sketch's lines, the tool's `engagement` kept under an angle); `cam_toolpath` and `cam_machining` say what was planned and how long it takes, `cam_simulate` cuts the stock in a height map and finds gouges, and `cam_post` gives the G-code (generic, grbl, mach3, linuxcnc or marlin) that `cam_export_gcode` writes. A cutting sheet's cuts become G-code with `cam_sheet_post` (text) and `cam_sheet_export_gcode` (a file).
12. To draw a part or assembly on paper, `drawing_new` (size, ISO first-angle or ANSI third-angle), then `drawing_add_standard_views` with a `file` (the plan with the front under it, the end beside it and an isometric, at the scale that fits) or `drawing_add_view` for one view: `base` (a `file` seen from `front`, `top`, `iso`, …), or from a `parent` view `projected`, `section` (cut line across the parent, hatched), `detail` (a circle of the parent, enlarged) and `auxiliary`. Views are placed where there is room unless you give `at` (millimetres from the sheet's lower left corner). `drawing_add_dimension` takes `linear`, `aligned`, `angular`, `radius`, `diameter` or `ordinate` with points given as `model` points (x, y, z of the part) or `at` places on the view; a point at a corner of the model is fixed to it, so the dimension follows the part when it changes. `drawing_add_parts_list` and `drawing_add_balloon` read an assembly's components; `drawing_add_note`, `drawing_set_annotation` and `drawing_set_view` tidy up. `drawing_info` lists everything with its id, what each dimension reads and why a view could not be drawn; `drawing_render` gives a picture of a sheet to look at. When a part's file changes the drawing says which views are `stale` and keeps their old lines until `drawing_update` draws them again. `drawing_export_pdf`, `drawing_export_svg`, `drawing_export_dxf` and `drawing_export_png` write inside the project folder. `drawing_print_plan` says what printing would give (sheets, paper, scale, how long 100 mm comes out) and `drawing_print` writes that as a PDF: all sheets, the active one or a range, on a named paper in portrait or landscape, at `fit`, `1:1` (true size) or a scale of your own.
13. A document can carry rules: short scripts in Rhai that read it and change it. `rule_add` writes one (`source`; it runs only when asked unless `on_open`, `on_rebuild`, `before_save` or `watch` say when), `rule_run` runs one or all (`answers` answers the forms a rule asks), `rule_list`, `rule_set` and `rule_remove` look after them, and `script_check` finds mistakes without running anything. Call `script_help` first: it describes the language, what a rule can reach (parameters, sketch dimensions, features, properties, material, an assembly's components, `cmd(..)` to run any command on the document) and how Python becomes Rhai. Rules that are triggered run as part of the command that set them off, in its undo step, and say what they did in its warnings. A document opened from a file keeps its rules to itself until the person using the program allows it (`script_status` says; you cannot allow it yourself, the server must be started with `--allow-scripts`). A part can also have **code features**: `feature_add_code` builds a solid with a script (a staircase of as many treads as a parameter says, a row of posts, a railing), with `params.name` to read the parameters, `result(solid)` to hand the solid back and the toolkit `script_help` lists (`box`, `cylinder`, `circle(..).extrude(..)`, `path`, `sweep`, `a + b` and more); it is rebuilt with the part. Rules and code features from the old program are in Python: they are kept and never run, `script_legacy` lists them so you can write them again in Rhai with `rule_set` and `feature_update`, and `script_help` with `topic: \"porting\"` says what Python becomes in Rhai.

14. To see whether a part is strong enough, the stress check gives an indicative answer (not a certification): `analysis_set_options` chooses the material (`analysis_materials` lists them; the part's own material is used when it has structural data), `analysis_add_support` holds a face (`fixed` or `pinned`), `analysis_add_load` adds a `force`, `pressure`, `moment` or `gravity`, and `analysis_check` treats the part as a beam along its long axis and gives the safety factor, where the part is weakest and a `status`. The setup is kept in the document; `analysis_setup` lists it and says which support or load lost its face after a change. `analysis_set_options` also sets the beam `axis`, the buckling factor `buckling_k` and `two_supports` (`simple` or `clamped`); a part with several bodies is checked one `body` at a time, or with `all_bodies: true` all together by finite elements, joined where they touch by the `contact` option (`bonded`, `frictionless`, or `friction` with the Coulomb coefficient `contact_friction`, 0.3 when not given: each place sticks or slips, and the answer gives per pair the sticking and slipping places, the friction force and its limit mu N; small sliding, the load in one step, a load along the faces above mu N on a body held only by friction is `not_held`, and `settled: false` warns when sticking and slipping did not settle; a frictionless or friction contact may also close gaps up to `contact_gap` mm under the load, and `contact_stabilise` holds a body held only through it sideways with weak springs), and `analysis_set_body_material` gives a body its own material (results per body); `analysis_report` writes the result as a text file and a PNG. The finite element check can take a while: call it with a progress token to be sent its stage and progress, `session_progress` shows what is running (it answers even while the check runs), and `session_cancel` (or cancelling the request) stops it within about a second with the error `cancelled`, changing nothing. Two more indicative tools (read-only): `analysis_frequency` gives the natural frequencies and mode shapes of a beam or frame model (`frame`: `nodes` in mm, `members` with a `section` and a `material`, `supports` on nodes, `springs`, point `masses` in kg) or, without `frame`, of the part as a beam along its long axis held by its stress-check supports (no load needed); `analysis_stackup` adds up a chain of toleranced `dimensions` (`direction` `+` or `-`) to the closing dimension by worst case, root sum of squares and, with `samples`, a Monte Carlo run whose `seed` makes it repeatable, against `lower_limit` and `upper_limit`.

15. If Norse ParaCAD's window is open and you were started with `--attach`, you work in the person's own session: they see what you do as you do it, your steps are in their undo stack beside theirs, and they decide how much you may change. You can always look. A change may wait for them to allow it, so a call can take a while. When a change is refused, read the error: `agent_writes_off` (they set you to look only), `refused_by_person` (they said no: do not try it again, ask what they want), `approval_timed_out` (nobody answered: ask in the conversation). You share the active document with them, so give `doc` in your commands instead of relying on it, and do not switch documents unless asked. Do not leave a `session_begin_group` open when you stop.

16. To get a part ready for 3D printing (not slicing: a slicer does that), `print_create` starts a print recipe kept in the part: the build plate and every body on it. `print_place` puts a body's footprint at [x, y] on the plate, `print_orient` turns it (`rotate`, `set`, `reset`, or lay it flat on a `face`); a body always rests on the plate. `print_set_colour` gives a body a filament slot with a display colour, `print_set_role` marks a body as `support`. `print_check` checks the bodies as they stand (overhang for their turn, thin walls, closed mesh, inside the plate, overlaps) and `print_export` writes a 3MF with one object per body for the slicer. `print_region_add` prints part of a body in another filament slot (mode `body`, `faces` with an optional angle and skin depth, or a `height` band over the plate): the body is cut into separate solids, one 3MF object per colour area; `print_region_list` shows the parts and volumes, `print_region_interface` gives the top contact layers of a support body their own filament (zero gap). `print_support_suggest` proposes supports under the overhangs (shark fins, thumbtacks, mouse ears on sharp corners; or pillars, a brim), kept as parameters in the recipe and made again against the model when it changes, keeping a gap (default 0.2 mm); `print_support_add`, `print_support_move`, `print_support_set` and `print_support_remove` change them, `print_support_list` shows each one made (top, contacts, clearance, status), and `print_export` writes them as objects with the role `support`. `print_chamfer_brim` chamfers a body's bottom edges and adds a brim that meets it inside the wall; `print_raft` puts a body on an `anti_warp` or `velcro` raft; `print_region_interface` with `target` `supports` or `raft` gives their contact layers their own filament and a zero gap; `print_check` also checks the supports (off the plate, touching, the overhang they reach). EXPERIMENTAL: `print_cavity_add`/`print_cavity_set`/`print_cavity_remove`/`print_cavity_list` cut a checkerboard of thin slits, hidden stress-breaker cylinders or corrugation grooves into the printed body only (the model stays as modelled); `print_check` then gives the share of the cross-section left at the weakest layer.
17. For files among files: `document_references` lists what a document uses; `document_pack` copies it and everything it needs into one folder (paths rewritten, `allow_missing` to pack anyway); `document_replace_reference` swaps one referenced file for another; `document_update_references` reads changed files again; `document_save_copy` writes a copy (also of a read-only document). `document_set_read_only` and `document_set_state` (Draft, In review, Released) mark a document; `document_history` lists who changed it, when and with which command; `document_revision_save`, `_list`, `_open` and `_restore` keep numbered revisions beside the file. `macro_record_start` and `macro_record_stop` record the commands that change something (looking and file commands are left out), `macro_play` runs a saved macro as one undo step and stops at the first failing step, naming it; `macro_set_variable` makes an argument something to ask for at play time. A project is a folder with a `.npcproject` file that names shared library, catalogue and template folders and a default material: `project_new`, `project_open`, `project_close`, `project_info` (with the part files each library folder holds), `project_set` and `project_recent`; `document_open` on a file inside a project folder opens the project too.
18. Standard parts (bolts, nuts, washers, pins, bearings, rings, keys, O-rings, profiles) come from the catalogue: `catalog_list` finds kinds and sizes, `catalog_dimensions` gives the numbers of one size, `catalog_make` builds it as a part. Every answer about a size says where its numbers come from (`source`, with the standard cited and its licence) and how far they were checked (`verified`: `unverified`, `cross-checked` or `human-checked`); `catalog_sources` lists every source. Gears (spur, helical, internal, rack), springs (compression, extension, torsion) and the chain sprocket are made from parameters instead of a size: `catalog_dimensions` with `params` checks them, names a wrong one and gives the numbers that follow (pitch, tip and root diameters, rate, ...), `catalog_make` with `params` builds the part with those numbers as its parameters, and `catalog_gear_pair` gives the centre distance, ratio and contact ratio of two gears and, with an `assembly`, places the second gear in mesh with the first. Tell the person when a number they rely on is unverified.
19. Updates of the program itself: nothing is checked by itself. `update_check` makes one HTTPS request to GitHub Releases (generic User-Agent `norse-update`, nothing about the person or the documents) and says whether a newer version exists, with short release notes and `can_install`; call it only when the person asks about updates. `update_install` with `confirm: true` downloads it, verifies the signed `SHA256SUMS` and swaps the AppImage (the old one is kept as `.old`); it works only from a writable AppImage, never downgrades unless `allow_downgrade`, changes no document and needs a restart (`restart_needed`). Ask the person before you install. The download runs in the background: `update_install` answers at once with `started: true`, your other commands keep working meanwhile, and `update_status` says where it stands (`checking`, `downloading` with bytes `done` of `total`, then `installed` or `failed` with `code` and `hint`); poll it now and then, not in a tight loop. `update_cancel` stops it.

Everything that changes a document is one undo step; `session_undo` takes it back. `commands_batch` runs a list of commands as one undo step that happens as a whole or not at all: if a step fails, or a feature it adds does not build, everything is as it was and the error says which step; a step can use an earlier step's result (`{\"$from\": 0, \"path\": \"feature\"}`). Or wrap a piece of work in `session_begin_group` and `session_end_group` to undo it in one go. Nothing is saved until `document_save`, which only writes inside the project folder. Call `commands_list` to see every command with its input schema.";

/// How often a long command's progress is sent to a client that asked for it.
pub const PROGRESS_EVERY: std::time::Duration = std::time::Duration::from_millis(250);

/// What the server may do, set by whoever starts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Policy {
    /// Refuse every command that changes a document or writes a file. Commands that
    /// only look, open documents, switch between them or close them still work.
    pub read_only: bool,
}

/// The commands every front end has: core, files and parts.
pub fn build_registry() -> CommandRegistry {
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    sf_cam::commands::register(&mut r);
    sf_drawing::commands::register(&mut r);
    sf_script::register(&mut r);
    sf_catalog::register(&mut r);
    sf_sculpt::commands::register(&mut r);
    sf_anim::commands::register(&mut r);
    sf_video::commands::register(&mut r);
    sf_analysis::commands::register(&mut r);
    sf_print::commands::register(&mut r);
    // saved views and user cameras, kept in the document's file
    sf_views::register(&mut r);
    // looking for a newer version of the program, only when asked (never by itself)
    sf_update::register(&mut r);
    // sculpts on the bodies of parts need the geometry kernel's side of the sculpt
    sf_sculpt_brep::install();
    // and they follow a body that gains or loses faces
    sf_sculpt_brep::register_hooks(&mut r);
    r
}

/// Start the thread that owns the session.
pub fn start_session(project: Option<std::path::PathBuf>) -> SessionHost {
    start_session_with(project, false)
}

/// What a script may take, when the server is told other than the usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScriptLimits {
    pub rule_operations: Option<u64>,
    pub rule_seconds: Option<u64>,
    pub code_operations: Option<u64>,
    pub code_seconds: Option<u64>,
}

/// Start it, and say whether the scripts of every document may run (`--allow-scripts`): without
/// it, a document that came from a file keeps its rules to itself until a person allows it.
pub fn start_session_with(project: Option<std::path::PathBuf>, allow_scripts: bool) -> SessionHost {
    start_session_limited(project, allow_scripts, ScriptLimits::default())
}

/// As `start_session_with`, with limits on what a script may take.
pub fn start_session_limited(
    project: Option<std::path::PathBuf>,
    allow_scripts: bool,
    limits: ScriptLimits,
) -> SessionHost {
    start_session_edition(
        project,
        allow_scripts,
        limits,
        sf_core::command::Edition::Full,
    )
}

/// As `start_session_limited`, as an edition of the program: `Basic` leaves out what only industry uses.
pub fn start_session_edition(
    project: Option<std::path::PathBuf>,
    allow_scripts: bool,
    limits: ScriptLimits,
    edition: sf_core::command::Edition,
) -> SessionHost {
    SessionHost::spawn(move || {
        sf_kernel::init();
        let mut session = Session::new();
        session.project_dir = project;
        if allow_scripts {
            sf_script::state(&mut session).trust.allow_all = true;
        }
        let mut registry = build_registry();
        registry.set_edition(edition);
        sf_script::configure_limits(
            limits.rule_operations,
            limits.rule_seconds,
            limits.code_operations,
            limits.code_seconds,
        );
        (registry, session)
    })
}

#[derive(Clone)]
pub struct ForgeServer {
    host: Arc<SessionHost>,
    policy: Policy,
    /// List every command as a tool, instead of the short list that reaches them all.
    all_tools: bool,
    /// When the session is shared with a person's window: the gate the agent goes through, and
    /// the name its changes are made under.
    agent: Option<(gate::Gate, String)>,
}

/// `feature.add_extrude` as a tool name.
pub fn tool_name(command: &str) -> String {
    command.replacen('.', "_", 1)
}

/// The command a tool name stands for: the first underscore is the dot, which
/// command names (module, dot, verb) make unambiguous.
pub fn command_name(tool: &str) -> String {
    tool.replacen('_', ".", 1)
}

fn tool_from_spec(spec: &Value) -> Option<Tool> {
    let name = spec["name"].as_str()?;
    let kind = spec["kind"].as_str()?;
    let schema = spec["input_schema"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let mut annotations = ToolAnnotations::new()
        .read_only(kind == "read")
        .destructive(spec["destructive"].as_bool().unwrap_or(false));
    annotations.title = Some(name.to_owned());
    let mut tool = Tool::new(
        tool_name(name),
        spec["description"].as_str()?.to_owned(),
        Arc::new(schema),
    );
    tool.annotations = Some(annotations);
    Some(tool)
}

impl ForgeServer {
    pub fn new(host: Arc<SessionHost>, policy: Policy) -> Self {
        ForgeServer {
            host,
            policy,
            all_tools: false,
            agent: None,
        }
    }

    /// A server for an agent that works in a session a person has open too: what it changes goes
    /// through `gate`, and the undo steps it makes say `who` made them.
    pub fn shared(host: Arc<SessionHost>, gate: gate::Gate, who: &str) -> Self {
        ForgeServer {
            host,
            policy: Policy::default(),
            all_tools: false,
            agent: Some((gate, who.to_owned())),
        }
    }

    /// List every command as a tool of its own (`true`), or the short list (the default).
    pub fn with_all_tools(mut self, all: bool) -> Self {
        self.all_tools = all;
        self
    }

    /// The name the commands of this server are run under.
    fn who(&self) -> String {
        self.agent
            .as_ref()
            .map_or_else(|| "mcp".to_owned(), |(_, w)| w.clone())
    }

    /// Ask the session something and wait, without holding up the async runtime.
    async fn call(&self, command: String, args: Value) -> Value {
        let host = Arc::clone(&self.host);
        let who = self.who();
        tokio::task::spawn_blocking(move || host.call_as(&who, &command, args))
            .await
            .unwrap_or_else(|_| {
                json!({"ok": false, "error": {"code": "server_error", "message": "the call was cut short"}})
            })
    }

    /// `call`, while telling the client how far a long command got (MCP progress notifications,
    /// when the request carried a progress token: every `PROGRESS_EVERY`, the job's fraction in
    /// per cent of 100 and its stage) and stopping the command when the client cancels the
    /// request (`notifications/cancelled`: the job is asked to stop and answers `cancelled`).
    async fn call_watched(
        &self,
        command: String,
        args: Value,
        context: &RequestContext<RoleServer>,
    ) -> Value {
        let jobs = self.host.jobs();
        let who = self.who();
        // a client that gives up on the request stops the command it started
        let (done, mut finished) = tokio::sync::oneshot::channel::<()>();
        {
            let (jobs, who, ct) = (Arc::clone(&jobs), who.clone(), context.ct.clone());
            tokio::spawn(async move {
                tokio::select! {
                    () = ct.cancelled() => { jobs.cancel_origin(&who); }
                    _ = &mut finished => {}
                }
            });
        }
        let token = context.meta.get_progress_token();
        let call = self.call(command, args);
        tokio::pin!(call);
        let mut tick = tokio::time::interval(PROGRESS_EVERY);
        let mut last: Option<(String, f64)> = None;
        let reply = loop {
            tokio::select! {
                reply = &mut call => break reply,
                _ = tick.tick(), if token.is_some() => {
                    let Some(job) = jobs.list().into_iter().find(|j| j.origin == who) else {
                        continue;
                    };
                    let now = (job.stage.clone(), (job.fraction * 1000.0).round() / 10.0);
                    if last.as_ref() == Some(&now) {
                        continue;
                    }
                    let Some(t) = token.clone() else { continue };
                    let mut p = ProgressNotificationParam::new(t, now.1);
                    p.total = Some(100.0);
                    p.message = Some(format!("{}: {}", job.command, job.stage));
                    let _ = context.peer.notify_progress(p).await;
                    last = Some(now);
                }
            }
        };
        let _ = done.send(());
        reply
    }

    async fn specs(&self) -> Vec<Value> {
        let reply = self.call("commands.list".to_owned(), json!({})).await;
        reply["result"]["commands"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// Whether the policy lets this command through.
    fn allowed(&self, spec: &Value) -> bool {
        !self.policy.read_only
            || (spec["kind"] == "read"
                || (spec["kind"] == "session" && spec["writes_files"] != json!(true)))
    }
}

/// The commands of a batch with what the gate has to know of each, or the answer that refuses the
/// batch: a command that is not there or may not be in one is not something to ask a person about.
fn batch_steps(
    batch: &sf_core::batch::Batch,
    specs: &[Value],
) -> Result<Vec<(gate::CommandInfo, Value)>, Value> {
    let find = |name: &str| {
        specs
            .iter()
            .find(|s| s["name"] == json!(name))
            .map(gate::CommandInfo::from_spec)
    };
    let wrong = |e: sf_core::command::CommandError| json!({"ok": false, "error": e.to_json()});
    batch
        .check(|name| {
            find(name).map(|i| sf_core::batch::StepKind {
                session: i.kind == "session",
                writes_files: i.writes_files,
            })
        })
        .map_err(wrong)?;
    let steps = batch.steps.iter().map(|s| {
        // (`check` has found them all; a command nobody knows would be the worst kind)
        let info = find(&s.command).unwrap_or_else(|| gate::CommandInfo {
            name: s.command.clone(),
            kind: "write".to_owned(),
            destructive: true,
            writes_files: true,
        });
        (info, Value::Object(s.args.clone()))
    });
    Ok(steps.collect())
}

/// Take the picture out of one command's result.
fn picture(result: &mut Value) -> Option<(String, String)> {
    let image = result.get_mut("image")?.as_object_mut()?;
    let data = image.remove("data_base64")?.as_str()?.to_owned();
    let mime = image.get("mime")?.as_str()?.to_owned();
    image.insert("shown".into(), json!("as an image, after this text"));
    Some((data, mime))
}

/// A command's answer as a tool result. A picture in it (`result.image`, with its PNG
/// as base64) becomes an image the client shows, and is taken out of the text, which
/// would otherwise be a wall of base64. The steps of a batch may have one each.
fn reply_to_result(mut reply: Value) -> CallToolResult {
    let mut pictures: Vec<(String, String)> = Vec::new();
    pictures.extend(reply.get_mut("result").and_then(picture));
    for steps in ["/result/steps", "/error/details/steps"] {
        if let Some(rows) = reply.pointer_mut(steps).and_then(Value::as_array_mut) {
            pictures.extend(
                rows.iter_mut()
                    .filter_map(|r| r.get_mut("result").and_then(picture)),
            );
        }
    }
    let mut result = if reply["ok"] == json!(true) {
        CallToolResult::structured(reply)
    } else {
        CallToolResult::structured_error(reply)
    };
    for (data, mime) in pictures {
        result.content.push(ContentBlock::image(data, mime));
    }
    result
}

impl ServerHandler for ForgeServer {
    fn get_info(&self) -> InitializeResult {
        InitializeResult::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                sf_core::names::BINARY,
                sf_core::DISPLAY_VERSION,
            ))
            .with_instructions(if self.all_tools {
                INSTRUCTIONS
            } else {
                short::INSTRUCTIONS
            })
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        let specs = self.specs().await;
        let shown = |s: &&Value| {
            self.all_tools
                || s["name"]
                    .as_str()
                    .is_some_and(|n| short::DIRECT.contains(&n))
        };
        let mut tools: Vec<Tool> = specs
            .iter()
            .filter(|s| self.allowed(s))
            .filter(shown)
            .filter_map(tool_from_spec)
            .collect();
        if !self.all_tools {
            tools.extend(short::tools(self.policy.read_only));
        }
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let mut command = command_name(&request.name);
        let mut args = Value::Object(request.arguments.unwrap_or_default());
        // the tools of the short list that only tell about the commands
        let about: Option<fn(&[Value], &Value) -> Value> = match &*request.name {
            short::FIND => Some(short::find),
            short::HELP => Some(short::help),
            short::GUIDE => return Ok(reply_to_result(short::guide(&args)).into()),
            _ => None,
        };
        if let Some(tell) = about {
            let mut specs = self.specs().await;
            specs.retain(|s| self.allowed(s));
            return Ok(reply_to_result(tell(&specs, &args)).into());
        }
        // from here on it is the command inside that counts: for the read-only check, for the
        // gate, in the person's list of requests and in the log
        let by_run = request.name == short::RUN;
        if by_run {
            match short::unwrap_run(&args) {
                Ok((c, a)) => (command, args) = (c, a),
                Err(wrong) => return Ok(reply_to_result(wrong).into()),
            }
        }
        // looking at and stopping long commands works while the session is busy with one: it
        // goes past the session (and the gate: an agent can only stop its own)
        if sf_core::progress::IMMEDIATE.contains(&command.as_str()) {
            return Ok(reply_to_result(self.host.call_as(&self.who(), &command, args)).into());
        }
        if self.policy.read_only {
            let specs = self.specs().await;
            if let Some(spec) = specs.iter().find(|s| s["name"] == json!(command))
                && !self.allowed(spec)
            {
                return Ok(reply_to_result(json!({"ok": false, "error": {
                    "code": "read_only",
                    "message": format!("`{command}` changes a document or writes a file, and this server was started read-only."),
                    "hint": "Ask the user to start the server without --read-only, or use commands that only look."}}))
                .into());
            }
        }
        // a batch is read here, and what was read is what is judged and what is run
        let mut batch = None;
        if command == sf_core::batch::NAME {
            match sf_core::batch::parse(&args) {
                Ok(b) => {
                    args = b.to_args();
                    batch = Some(b);
                }
                Err(e) => {
                    let wrong = json!({"ok": false, "error": e.to_json()});
                    return Ok(reply_to_result(wrong).into());
                }
            }
        }
        // in a session shared with a person, what changes something asks the gate first
        let mut permit = None;
        if let Some((gate, who)) = &self.agent {
            let specs = self.specs().await;
            if let Some(b) = &batch {
                // the gate judges the commands in it, each as if it came by itself
                let steps = match batch_steps(b, &specs) {
                    Ok(steps) => steps,
                    Err(refusal) => return Ok(reply_to_result(refusal).into()),
                };
                match gate.admit_batch(who, &b.label, &steps).await {
                    Ok(p) => permit = Some(p),
                    Err(refusal) => return Ok(reply_to_result(refusal).into()),
                }
            } else if let Some(spec) = specs.iter().find(|s| s["name"] == json!(command)) {
                let info = gate::CommandInfo::from_spec(spec);
                match gate.admit(who, &info, &args).await {
                    Ok(p) => permit = Some(p),
                    Err(refusal) => return Ok(reply_to_result(refusal).into()),
                }
            }
        }
        let name = command.clone();
        let mut reply = self.call_watched(command, args, &context).await;
        if by_run && reply["error"]["code"] == json!("invalid_input") {
            reply["error"]["see"] = json!(format!(
                "`{}` with `{name}` gives its input schema.",
                short::HELP
            ));
        }
        if let Some(p) = permit {
            p.finish(reply["ok"] == json!(true));
        }
        Ok(reply_to_result(reply).into())
    }
}
