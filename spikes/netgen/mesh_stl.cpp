// SPIKE: tetrahedral meshing through the nglib C++/C API.
//
//   mesh_stl in.stl out.txt [options]          mode stl (default): Netgen re-meshes the surface
//   mesh_stl x.stl out.txt --surf surface.txt  mode surf: the given triangles are used as the
//                                              boundary mesh as they are (volume meshing only)
//
// Options:
//   --maxh H            global maximum element size (mm), default 10
//   --grading G         0..1, default 0.3 (nglib default)
//   --fineness F        0..1, default 0.5
//   --order2            quadratic tets (Ng_STL_Generate_SecondOrder / Ng_Generate_SecondOrder)
//   --box x0,y0,z0,x1,y1,z1,h   Ng_RestrictMeshSizeBox after the edges are made
//   --point x,y,z,h     Ng_RestrictMeshSizePoint (repeatable)
//   --sizefile FILE     mesh-size file given to Ng_STL_MakeEdges (meshsize_filename)
//   --addtri            read the ASCII STL here and hand it over with Ng_STL_NewGeometry/Ng_STL_AddTriangle
//                       (what the Rust side would do; Ng_STL_LoadGeometry does not report a missing file)
//   --quiet             no Netgen console output
//
// Output (text): "nodes N", N lines x y z, "tets M [order]", M lines of 4 (or 10) 0-based node
// indices in Netgen's own order, "surf K", K lines of 3 node indices (the boundary triangles
// Netgen holds, 0-based) and a "timing" line.
// Built against third_party/netgen/install (see tools/netgen.sh and build.sh).
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iostream>
#include <string>
#include <vector>

namespace nglib {
#include <nglib.h>
}
using namespace nglib;

static double now() {
    using namespace std::chrono;
    return duration<double>(steady_clock::now().time_since_epoch()).count();
}

static std::vector<double> parse_list(const char *s) {
    std::vector<double> v;
    char *e;
    while (*s) {
        v.push_back(strtod(s, &e));
        if (e == s) break;
        s = (*e == ',') ? e + 1 : e;
    }
    return v;
}

int main(int argc, char **argv) {
    std::string in, out, surf_file;
    bool surf_mode = false, order2 = false, addtri = false;
    double maxh = 10, grading = 0.3, fineness = 0.5;
    std::string sizefile;
    std::vector<std::vector<double>> boxes, points;
    std::vector<std::string> pos;
    for (int i = 1; i < argc; i++) {
        std::string a = argv[i];
        auto next = [&]() { return std::string(argv[++i]); };
        if (a == "--surf") { surf_mode = true; surf_file = next(); }
        else if (a == "--maxh") maxh = atof(next().c_str());
        else if (a == "--grading") grading = atof(next().c_str());
        else if (a == "--fineness") fineness = atof(next().c_str());
        else if (a == "--order2") order2 = true;
        else if (a == "--addtri") addtri = true;
        else if (a == "--box") boxes.push_back(parse_list(next().c_str()));
        else if (a == "--point") points.push_back(parse_list(next().c_str()));
        else if (a == "--sizefile") sizefile = next();
        else if (a == "--quiet") { /* handled below */ }
        else pos.push_back(a);
    }
    if (pos.size() != 2) { std::cerr << "usage: mesh_stl [--surf] in out [options]\n"; return 2; }
    in = surf_mode ? surf_file : pos[0]; out = pos[1];   // in surf mode the STL argument is ignored

    bool quiet = false;
    for (int i = 1; i < argc; i++) if (!strcmp(argv[i], "--quiet")) quiet = true;
    if (quiet) { if (!freopen("/dev/null", "w", stdout)) {} }

    double t0 = now();
    Ng_Init();
    Ng_Mesh *mesh = Ng_NewMesh();
    Ng_Meshing_Parameters mp;
    mp.maxh = maxh;
    mp.grading = grading;
    mp.fineness = fineness;
    mp.second_order = 0;
    // The mesh-size file name must outlive the calls.
    if (!sizefile.empty()) mp.meshsize_filename = const_cast<char *>(sizefile.c_str());

    Ng_STL_Geometry *geom = nullptr;
    double t_surf = 0;
    if (!surf_mode) {
        if (addtri) {
            std::ifstream f(in);
            if (!f) { std::cerr << "cannot read STL " << in << "\n"; return 1; }
            geom = Ng_STL_NewGeometry();
            std::string w; double v[9]; int k = 0;
            while (f >> w) {
                if (w != "vertex") continue;
                f >> v[3*k] >> v[3*k+1] >> v[3*k+2];
                if (++k == 3) { Ng_STL_AddTriangle(geom, v, v + 3, v + 6); k = 0; }
            }
        } else {
            geom = Ng_STL_LoadGeometry(in.c_str());
        }
        if (!geom) { std::cerr << "cannot read STL " << in << "\n"; return 1; }
        if (Ng_STL_InitSTLGeometry(geom) != NG_OK) { std::cerr << "InitSTLGeometry failed\n"; return 1; }
        if (Ng_STL_MakeEdges(geom, mesh, &mp) != NG_OK) { std::cerr << "MakeEdges failed\n"; return 1; }
        for (auto &b : boxes) Ng_RestrictMeshSizeBox(mesh, &b[0], &b[3], b[6]);
        for (auto &p : points) Ng_RestrictMeshSizePoint(mesh, &p[0], p[3]);
        if (Ng_STL_GenerateSurfaceMesh(geom, mesh, &mp) != NG_OK) { std::cerr << "surface meshing failed\n"; return 1; }
        t_surf = now() - t0;
    } else {
        std::ifstream f(in);
        std::string tag; int n, m;
        f >> tag >> n;
        for (int i = 0; i < n; i++) { double p[3]; f >> p[0] >> p[1] >> p[2]; Ng_AddPoint(mesh, p); }
        f >> tag >> m;
        for (int i = 0; i < m; i++) {
            int t[3]; f >> t[0] >> t[1] >> t[2];
            for (int k = 0; k < 3; k++) t[k] += 1;     // nglib is 1-based
            Ng_AddSurfaceElement(mesh, NG_TRIG, t);
        }
        if (!f) { std::cerr << "bad surface file\n"; return 1; }
    }
    double t1 = now();
    Ng_Result r = Ng_GenerateVolumeMesh(mesh, &mp);
    if (r != NG_OK) { std::cerr << "volume meshing failed: " << r << "\n"; return 1; }
    double t2 = now();
    if (order2) {
        if (geom) Ng_STL_Generate_SecondOrder(geom, mesh);
        else Ng_Generate_SecondOrder(mesh);
    }
    double t3 = now();

    int np = Ng_GetNP(mesh), ne = Ng_GetNE(mesh), nse = Ng_GetNSE(mesh);
    std::ofstream o(out);
    o.precision(17);
    o << "nodes " << np << "\n";
    for (int i = 1; i <= np; i++) { double x[3]; Ng_GetPoint(mesh, i, x); o << x[0] << " " << x[1] << " " << x[2] << "\n"; }
    o << "tets " << ne << " " << (order2 ? 2 : 1) << "\n";
    for (int i = 1; i <= ne; i++) {
        int pi[NG_VOLUME_ELEMENT_MAXPOINTS];
        Ng_Volume_Element_Type et = Ng_GetVolumeElement(mesh, i, pi);
        int nn = (et == NG_TET10) ? 10 : (et == NG_TET ? 4 : 0);
        if (!nn) { std::cerr << "unexpected element type " << et << "\n"; return 1; }
        for (int k = 0; k < nn; k++) o << pi[k] - 1 << (k + 1 < nn ? " " : "\n");
    }
    o << "surf " << nse << "\n";
    for (int i = 1; i <= nse; i++) {
        int pi[NG_SURFACE_ELEMENT_MAXPOINTS];
        Ng_GetSurfaceElement(mesh, i, pi);
        o << pi[0] - 1 << " " << pi[1] - 1 << " " << pi[2] - 1 << "\n";
    }
    o << "timing surface " << t_surf << " volume " << (t2 - t1) << " second_order " << (t3 - t2)
      << " total " << (now() - t0) << "\n";
    Ng_DeleteMesh(mesh);
    Ng_Exit();
    return 0;
}
