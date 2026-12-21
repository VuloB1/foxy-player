// - Le dice al linker dónde está mpv.lib.
// - Incrusta el ícono del programa y los de la barra de tareas en el .exe.
// - Copia junto al .exe lo que necesita en tiempo de ejecución:
//   libmpv-2.dll, yt-dlp.exe y deno.exe (si están). Los shaders de Anime4K
//   van dentro del propio .exe (ver player.rs).
use std::path::Path;

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let libmpv = root.join("libmpv");
    println!("cargo:rustc-link-search=native={}", libmpv.display());
    println!("cargo:rerun-if-changed=libmpv");
    println!("cargo:rerun-if-changed=assets");
    println!("cargo:rerun-if-changed=shaders");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        // Recurso 1: ícono principal (GPUI lo usa para la ventana)
        res.set_icon("assets/foxy.ico");
        // Íconos de los botones de la vista previa de la barra de tareas
        res.set_icon_with_id("assets/tb-prev.ico", "101");
        res.set_icon_with_id("assets/tb-play.ico", "102");
        res.set_icon_with_id("assets/tb-pause.ico", "103");
        res.set_icon_with_id("assets/tb-next.ico", "104");
        res.set("ProductName", "Foxy Player");
        res.set("FileDescription", "Foxy Player");
        res.compile().expect("no se pudieron incrustar los íconos");
    }

    // OUT_DIR = target/<perfil>/build/<crate>/out → subimos 3 niveles
    let Ok(out) = std::env::var("OUT_DIR") else { return };
    let Some(target) = Path::new(&out).ancestors().nth(3) else { return };
    for file in ["libmpv-2.dll", "yt-dlp.exe", "deno.exe"] {
        let src = libmpv.join(file);
        if src.exists() {
            let _ = std::fs::copy(&src, target.join(file));
        }
    }
}
