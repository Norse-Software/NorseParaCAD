// Norse ParaCAD: a plain C interface to the Netgen tetrahedral mesher (nglib).
//
// This file is Norse ParaCAD's own code (MIT licence). It is built by tools/netgen.sh into
// third_party/netgen/install/lib/librf_netgen.so, which links dynamically to libnglib.so and
// libngcore.so (LGPL-2.1, separate files the user can replace with an own build). The Rust crate
// sf-netgen loads this library at run time; nothing in Norse ParaCAD links to Netgen when it is built.
//
// What the shim hides from the Rust side:
//  * the C++ class Ng_Meshing_Parameters (its constructor lives in the library),
//  * Netgen's global state (netgen::mparam and the STL reader's triangle list are globals): one
//    meshing at a time per process, behind a mutex,
//  * Netgen's console output: stdout and stderr are pointed at /dev/null during the call and put
//    back afterwards, so nothing reaches the program's own (JSON) stdout,
//  * C++ exceptions: caught, turned into an error code and a message (rf_ng_last_error),
//  * silent failures: Netgen returns NG_OK with no elements for an inward-facing or open surface;
//    the shim checks the counts and reports RF_NG_NO_ELEMENTS.
//  * watching and stopping a meshing from another thread (interface version 2): rf_ng_progress
//    gives the step under way (our own counter) and Netgen's percentage within it; rf_ng_cancel
//    sets Netgen's own stop flag (ngcore::multithread.terminate, which its meshing loops check,
//    as its own window's Stop button does). The flag is cleared when a meshing starts; a meshing
//    that saw it answers RF_NG_CANCELLED and frees everything it made.
//
// Ng_Init and Ng_Exit are empty functions in this Netgen release; they are called once per
// meshing, around the work, which is what the library documents.
//
// Output: the nodes (x, y, z) and the tetrahedra (10 node numbers each, 0-based) in Netgen's own
// order and orientation; sf_fem::netgen::tet_from_netgen turns them into Norse ParaCAD's.

#include <atomic>
#include <cstdio>
#include <cstring>
#include <exception>
#include <fcntl.h>
#include <iostream>
#include <map>
#include <mutex>
#include <string>
#include <unistd.h>
#include <vector>

#include <core/version.hpp>
#include <meshing.hpp>
#include <netgen_version.hpp>
#include <stlgeom/stlgeom.hpp>

namespace nglib {
#include <nglib.h>
}

// Netgen's global parameters: defined (and exported) by libnglib, not declared in its headers.
namespace netgen {
extern DLL_HEADER MeshingParameters mparam;
extern DLL_HEADER STLParameters stlparam;
} // namespace netgen

#define RF_NG_ABI 3

extern "C" {

// Options of one meshing. Mirrored by `RfNgOptions` in crates/sf-netgen/src/ffi.rs.
typedef struct RfNgOptions {
    double maxh;          // global largest element size (> 0)
    double minh;          // global smallest element size (0: Netgen's default)
    double grading;       // 0..1, Netgen's default 0.3
    int second_order;     // 1: T10 (always from Rust), 0: T4
    int nboxes;           // number of refinement boxes
    const double *boxes;  // nboxes * 7: xmin ymin zmin xmax ymax zmax h
    int npoints;          // number of refinement points
    const double *points; // npoints * 4: x y z h
    // interface version 3 (0 in any of these: Netgen's default)
    double curvature_safety; // elements per radius of curvature (0: off, Netgen's default)
    double chart_distance;   // size near close charts, times their distance (1.2); < 0: off
    double line_length;      // size near short edges, times their length (0.5); < 0: off
    int opt_steps_3d;        // passes of the volume optimisation (3); > 0
    int opt_steps_2d;        // passes of the surface optimisation (3); > 0
} RfNgOptions;

typedef struct RfNgResult {
    std::vector<double> nodes; // 3 per node
    std::vector<int> tets;     // per_tet per tetrahedron, 0-based
    int per_tet;
    int surface_triangles;
} RfNgResult;

enum {
    RF_NG_OK = 0,
    RF_NG_BAD_INPUT = 1,        // counts, indices or options out of range
    RF_NG_SURFACE_REJECTED = 2, // Ng_STL_InitSTLGeometry refused the surface (open, bad)
    RF_NG_EDGES_FAILED = 3,     // Ng_STL_MakeEdges failed
    RF_NG_SURFACE_MESH_FAILED = 4, // no surface triangles came out
    RF_NG_VOLUME_MESH_FAILED = 5,  // Ng_GenerateVolumeMesh returned an error
    RF_NG_NO_ELEMENTS = 6,      // "success" with no tetrahedra (inward-facing or open surface)
    RF_NG_EXCEPTION = 7,        // a C++ exception from Netgen
    RF_NG_UNEXPECTED_ELEMENT = 8, // an element that is not a tetrahedron
    RF_NG_CANCELLED = 9,        // rf_ng_cancel was called during the meshing
};

// The step of the meshing under way (rf_ng_progress): 0 none, 1 reading the surface, 2 finding
// edges, 3 surface mesh, 4 volume mesh, 5 second order, 6 handing the result over.
enum {
    RF_NG_STEP_IDLE = 0,
    RF_NG_STEP_SURFACE_IN = 1,
    RF_NG_STEP_EDGES = 2,
    RF_NG_STEP_SURFACE_MESH = 3,
    RF_NG_STEP_VOLUME_MESH = 4,
    RF_NG_STEP_SECOND_ORDER = 5,
    RF_NG_STEP_RESULT = 6,
};

int rf_ng_abi(void);
const char *rf_ng_version(void);
const char *rf_ng_built_against(void);
const char *rf_ng_last_error(void);
int rf_ng_mesh(const double *verts, int nv, const int *tris, int nt, const RfNgOptions *opts,
               RfNgResult **out);
int rf_ng_result_nodes(const RfNgResult *r, const double **xyz);
int rf_ng_result_tets(const RfNgResult *r, const int **idx, int *per_tet);
int rf_ng_result_surface_triangles(const RfNgResult *r);
void rf_ng_result_free(RfNgResult *r);
int rf_ng_progress(double *percent);
void rf_ng_cancel(void);
}

namespace {

std::mutex g_lock;
thread_local std::string g_error;
std::atomic<int> g_step{RF_NG_STEP_IDLE};

bool stop_asked() { return ngcore::multithread.terminate != 0; }

// Sets the step while it lives and puts it back to idle at the end, however the meshing ends.
struct Steps {
    Steps() { g_step.store(RF_NG_STEP_SURFACE_IN); }
    ~Steps() { g_step.store(RF_NG_STEP_IDLE); }
    Steps(const Steps &) = delete;
    Steps &operator=(const Steps &) = delete;
    void at(int step) { g_step.store(step); }
};

int fail(int code, const std::string &why) {
    g_error = why;
    return code;
}

// Points stdout and stderr at /dev/null while it lives, and back afterwards (flushing both the
// C and the C++ buffers on the way in and out, so no Netgen text is written later).
class Silence {
  public:
    Silence() {
        std::cout.flush();
        std::cerr.flush();
        fflush(stdout);
        fflush(stderr);
        saved_out_ = dup(1);
        saved_err_ = dup(2);
        int null_fd = open("/dev/null", O_WRONLY);
        if (null_fd >= 0) {
            dup2(null_fd, 1);
            dup2(null_fd, 2);
            close(null_fd);
        }
    }
    ~Silence() {
        std::cout.flush();
        std::cerr.flush();
        fflush(stdout);
        fflush(stderr);
        if (saved_out_ >= 0) {
            dup2(saved_out_, 1);
            close(saved_out_);
        }
        if (saved_err_ >= 0) {
            dup2(saved_err_, 2);
            close(saved_err_);
        }
    }
    Silence(const Silence &) = delete;
    Silence &operator=(const Silence &) = delete;

  private:
    int saved_out_ = -1;
    int saved_err_ = -1;
};

// Owns the Netgen objects of one meshing. nglib has no function to delete an STL geometry (it
// is a plain `new STLGeometry` the mesh refers to without owning it), so it is deleted here
// through its own type, after the mesh.
struct Session {
    nglib::Ng_Mesh *mesh = nullptr;
    nglib::Ng_STL_Geometry *geom = nullptr;
    Session() {
        nglib::Ng_Init();
        mesh = nglib::Ng_NewMesh();
    }
    ~Session() {
        if (mesh) nglib::Ng_DeleteMesh(mesh);
        if (geom) delete static_cast<netgen::STLGeometry *>(static_cast<void *>(geom));
        nglib::Ng_Exit();
    }
    Session(const Session &) = delete;
    Session &operator=(const Session &) = delete;
};

bool is_finite_number(double x) { return x == x && x - x == 0.0; }

// The number of equal steps (at least 1) that cover min..max with steps of at most h.
long box_steps(double lo, double hi, double h) {
    double n = (hi - lo) / h;
    long k = (long)n;
    if (k < n) k++;
    return k < 1 ? 1 : k;
}

// Size refinement samples a box gives (see the loop in mesh_locked), or -1 when it is more than
// RF_NG_MAX_BOX_SAMPLES.
#define RF_NG_MAX_BOX_SAMPLES 2000000L
long box_samples(const double *bx) {
    long total = 1;
    for (int d = 0; d < 3; d++) {
        double n = (bx[3 + d] - bx[d]) / bx[6];
        if (!(n < (double)RF_NG_MAX_BOX_SAMPLES)) return -1;
        total *= box_steps(bx[d], bx[3 + d], bx[6]) + 1;
        if (total > RF_NG_MAX_BOX_SAMPLES) return -1;
    }
    return total;
}

int mesh_locked(const double *verts, const int *tris, int nt, const RfNgOptions *o,
                RfNgResult **out) {
    using namespace nglib;
    Steps steps;
#define RF_NG_CHECK_STOP()                                                                       \
    do {                                                                                         \
        if (stop_asked()) return fail(RF_NG_CANCELLED, "cancelled");                            \
    } while (0)
    Session s;
    Ng_Meshing_Parameters mp;
    mp.maxh = o->maxh;
    if (o->minh > 0) mp.minh = o->minh;
    mp.grading = o->grading;
    mp.second_order = 0; // done explicitly below, with the STL geometry
    if (o->curvature_safety > 0) mp.elementspercurve = o->curvature_safety;
    if (o->opt_steps_3d > 0) mp.optsteps_3d = o->opt_steps_3d;
    if (o->opt_steps_2d > 0) mp.optsteps_2d = o->opt_steps_2d;
    // the STL parameters are one global object: back to the defaults, then this meshing's
    netgen::stlparam = netgen::STLParameters();
    if (o->chart_distance < 0) netgen::stlparam.resthchartdistenable = false;
    if (o->chart_distance > 0) netgen::stlparam.resthchartdistfac = o->chart_distance;
    if (o->line_length < 0) netgen::stlparam.resthlinelengthenable = false;
    if (o->line_length > 0) netgen::stlparam.resthlinelengthfac = o->line_length;
    if (o->curvature_safety > 0) {
        netgen::stlparam.resthsurfcurvenable = true;
        netgen::stlparam.resthsurfcurvfac = o->curvature_safety;
    }
    s.geom = Ng_STL_NewGeometry();
    Ng_STL_Geometry *geom = s.geom;
    if (!geom) return fail(RF_NG_EXCEPTION, "Netgen could not make an STL geometry");
    for (int t = 0; t < nt; t++) {
        double p[3][3];
        for (int k = 0; k < 3; k++) {
            int v = tris[3 * t + k];
            for (int d = 0; d < 3; d++) p[k][d] = verts[3 * v + d];
        }
        Ng_STL_AddTriangle(geom, p[0], p[1], p[2]);
    }
    if (Ng_STL_InitSTLGeometry(geom) != NG_OK) {
        RF_NG_CHECK_STOP();
        return fail(RF_NG_SURFACE_REJECTED,
                    "Netgen rejected the surface (it must be closed and consistently oriented)");
    }
    RF_NG_CHECK_STOP();
    steps.at(RF_NG_STEP_EDGES);
    if (Ng_STL_MakeEdges(geom, s.mesh, &mp) != NG_OK) {
        RF_NG_CHECK_STOP();
        return fail(RF_NG_EDGES_FAILED, "Netgen could not find the edges of the surface");
    }
    RF_NG_CHECK_STOP();
    // Boxes are sampled here rather than with Ng_RestrictMeshSizeBox, whose loop
    // `for (x = min; x < max; x += h)` does nothing for a flat box (a plane face): both ends are
    // included, at most `h` apart, so a flat or thin box restricts the size on its whole area.
    for (int b = 0; b < o->nboxes; b++) {
        const double *bx = o->boxes + 7 * b;
        double h = bx[6];
        long n[3];
        for (int d = 0; d < 3; d++) n[d] = box_steps(bx[d], bx[3 + d], h);
        for (long i = 0; i <= n[0]; i++)
            for (long j = 0; j <= n[1]; j++)
                for (long k = 0; k <= n[2]; k++) {
                    double p[3] = {bx[0] + (bx[3] - bx[0]) * i / (double)n[0],
                                   bx[1] + (bx[4] - bx[1]) * j / (double)n[1],
                                   bx[2] + (bx[5] - bx[2]) * k / (double)n[2]};
                    Ng_RestrictMeshSizePoint(s.mesh, p, h);
                }
    }
    for (int i = 0; i < o->npoints; i++) {
        double p[3] = {o->points[4 * i], o->points[4 * i + 1], o->points[4 * i + 2]};
        Ng_RestrictMeshSizePoint(s.mesh, p, o->points[4 * i + 3]);
    }
    RF_NG_CHECK_STOP();
    steps.at(RF_NG_STEP_SURFACE_MESH);
    Ng_STL_GenerateSurfaceMesh(geom, s.mesh, &mp); // always says NG_OK: check the count
    RF_NG_CHECK_STOP();
    int nse = Ng_GetNSE(s.mesh);
    if (nse <= 0)
        return fail(RF_NG_SURFACE_MESH_FAILED, "Netgen made no surface mesh of the surface");
    steps.at(RF_NG_STEP_VOLUME_MESH);
    Ng_Result r = Ng_GenerateVolumeMesh(s.mesh, &mp);
    RF_NG_CHECK_STOP();
    if (r != NG_OK)
        return fail(RF_NG_VOLUME_MESH_FAILED,
                    "Netgen's volume meshing failed (code " + std::to_string((int)r) + ")");
    int ne = Ng_GetNE(s.mesh);
    if (ne <= 0)
        return fail(RF_NG_NO_ELEMENTS,
                    "Netgen made no tetrahedra (the surface faces inwards or is not closed)");
    steps.at(RF_NG_STEP_SECOND_ORDER);
    if (o->second_order) Ng_STL_Generate_SecondOrder(geom, s.mesh);
    RF_NG_CHECK_STOP();
    steps.at(RF_NG_STEP_RESULT);

    auto *res = new RfNgResult();
    int np = Ng_GetNP(s.mesh);
    ne = Ng_GetNE(s.mesh);
    res->nodes.resize(3 * (size_t)np);
    for (int i = 1; i <= np; i++) Ng_GetPoint(s.mesh, i, &res->nodes[3 * (size_t)(i - 1)]);
    res->per_tet = o->second_order ? 10 : 4;
    res->tets.reserve((size_t)ne * res->per_tet);
    for (int i = 1; i <= ne; i++) {
        int pi[NG_VOLUME_ELEMENT_MAXPOINTS];
        Ng_Volume_Element_Type et = Ng_GetVolumeElement(s.mesh, i, pi);
        int nn = et == NG_TET10 ? 10 : (et == NG_TET ? 4 : 0);
        if (nn != res->per_tet) {
            delete res;
            return fail(RF_NG_UNEXPECTED_ELEMENT,
                        "Netgen returned an element of type " + std::to_string((int)et) +
                            " where a tetrahedron with " + std::to_string(nn) +
                            " nodes was expected");
        }
        for (int k = 0; k < nn; k++) res->tets.push_back(pi[k] - 1);
    }
    res->surface_triangles = Ng_GetNSE(s.mesh);
    *out = res;
    return RF_NG_OK;
#undef RF_NG_CHECK_STOP
}

} // namespace

extern "C" {

int rf_ng_abi(void) { return RF_NG_ABI; }

// The Netgen version of the library loaded now (from libngcore).
const char *rf_ng_version(void) {
    static std::string v;
    static std::once_flag once;
    std::call_once(once, [] {
        try {
            v = ngcore::GetLibraryVersion("netgen").to_string();
        } catch (...) {
            v = "unknown";
        }
    });
    return v.c_str();
}

// The Netgen version this shim was compiled against.
const char *rf_ng_built_against(void) { return NETGEN_VERSION; }

const char *rf_ng_last_error(void) { return g_error.c_str(); }

int rf_ng_mesh(const double *verts, int nv, const int *tris, int nt, const RfNgOptions *opts,
               RfNgResult **out) {
    g_error.clear();
    if (!out) return fail(RF_NG_BAD_INPUT, "no place for the result");
    *out = nullptr;
    if (!verts || !tris || !opts || nv < 3 || nt < 4)
        return fail(RF_NG_BAD_INPUT, "the surface needs at least 3 points and 4 triangles");
    for (long i = 0; i < 3L * nv; i++)
        if (!is_finite_number(verts[i])) return fail(RF_NG_BAD_INPUT, "a point is not a finite number");
    for (long i = 0; i < 3L * nt; i++)
        if (tris[i] < 0 || tris[i] >= nv)
            return fail(RF_NG_BAD_INPUT, "a triangle names a point that does not exist");
    if (!(opts->maxh > 0) || !is_finite_number(opts->maxh))
        return fail(RF_NG_BAD_INPUT, "the element size must be a positive number");
    if (!(opts->grading >= 0 && opts->grading <= 1))
        return fail(RF_NG_BAD_INPUT, "the grading must be between 0 and 1");
    if (!is_finite_number(opts->curvature_safety) || opts->curvature_safety < 0 ||
        !is_finite_number(opts->chart_distance) || !is_finite_number(opts->line_length) ||
        opts->opt_steps_3d < 0 || opts->opt_steps_3d > 100 || opts->opt_steps_2d < 0 ||
        opts->opt_steps_2d > 100)
        return fail(RF_NG_BAD_INPUT, "a refinement factor or an optimisation count is out of range");
    if (opts->nboxes < 0 || (opts->nboxes > 0 && !opts->boxes) || opts->npoints < 0 ||
        (opts->npoints > 0 && !opts->points))
        return fail(RF_NG_BAD_INPUT, "bad refinement lists");
    for (int b = 0; b < opts->nboxes; b++) {
        const double *bx = opts->boxes + 7 * b;
        for (int d = 0; d < 7; d++)
            if (!is_finite_number(bx[d]))
                return fail(RF_NG_BAD_INPUT, "a refinement box is not finite");
        if (!(bx[6] > 0)) return fail(RF_NG_BAD_INPUT, "a refinement box needs a positive size");
        for (int d = 0; d < 3; d++)
            if (bx[3 + d] < bx[d])
                return fail(RF_NG_BAD_INPUT, "a refinement box has its corners swapped");
        if (box_samples(bx) < 0)
            return fail(RF_NG_BAD_INPUT, "a refinement box is too large for its size");
    }
    for (int p = 0; p < opts->npoints; p++)
        if (!(opts->points[4 * p + 3] > 0) || !is_finite_number(opts->points[4 * p]) ||
            !is_finite_number(opts->points[4 * p + 1]) || !is_finite_number(opts->points[4 * p + 2]))
            return fail(RF_NG_BAD_INPUT, "a refinement point needs a positive size");

    std::lock_guard<std::mutex> guard(g_lock);
    Silence quiet;
    // a stop asked for an earlier meshing must not stop this one (rf_ng_cancel is called again,
    // until the meshing returns, by a caller that wants this one stopped)
    ngcore::multithread.terminate = 0;
    try {
        return mesh_locked(verts, tris, nt, opts, out);
    } catch (const std::exception &e) {
        // Netgen throws ("Meshing stopped") when its stop flag is seen in some loops
        if (stop_asked()) return fail(RF_NG_CANCELLED, "cancelled");
        return fail(RF_NG_EXCEPTION, std::string("Netgen failed: ") + e.what());
    } catch (...) {
        if (stop_asked()) return fail(RF_NG_CANCELLED, "cancelled");
        return fail(RF_NG_EXCEPTION, "Netgen failed with an unknown exception");
    }
}

int rf_ng_result_nodes(const RfNgResult *r, const double **xyz) {
    if (!r) return 0;
    if (xyz) *xyz = r->nodes.data();
    return (int)(r->nodes.size() / 3);
}

int rf_ng_result_tets(const RfNgResult *r, const int **idx, int *per_tet) {
    if (!r) return 0;
    if (idx) *idx = r->tets.data();
    if (per_tet) *per_tet = r->per_tet;
    return r->per_tet ? (int)(r->tets.size() / r->per_tet) : 0;
}

int rf_ng_result_surface_triangles(const RfNgResult *r) { return r ? r->surface_triangles : 0; }

void rf_ng_result_free(RfNgResult *r) { delete r; }

// The step under way (RF_NG_STEP_*) and, in *percent, Netgen's own percentage within its current
// task (it starts again from 0 for each of Netgen's tasks: a rough sign of life, not a measure).
// Safe to call from any thread while a meshing runs; never takes the meshing lock.
int rf_ng_progress(double *percent) {
    if (percent) {
        double p = ngcore::multithread.percent;
        *percent = (p >= 0.0 && p <= 100.0) ? p : 0.0;
    }
    return g_step.load();
}

// Ask the meshing under way to stop (Netgen's own stop flag). Safe to call from any thread, at
// any time; a meshing that starts later clears it.
void rf_ng_cancel(void) { ngcore::multithread.terminate = 1; }
}
