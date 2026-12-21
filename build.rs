// Keep resource generation independent from image editors and build dependencies.
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = env::var("TARGET").unwrap();
    if !target.contains("windows") {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("tide.ico"), icon()).unwrap();
    fs::write(
        out.join("tide.rc"),
        r#"
1 ICON "tide.ico"
1 VERSIONINFO
 FILEVERSION 0,2,0,0
 PRODUCTVERSION 0,2,0,0
 FILEOS 0x40004L
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "Tide desktop companion\0"
   VALUE "FileVersion", "0.2.0\0"
   VALUE "OriginalFilename", "Tide.exe\0"
   VALUE "ProductName", "Tide\0"
   VALUE "ProductVersion", "0.2.0\0"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#,
    )
    .unwrap();
    let file = if target.ends_with("gnullvm") {
        let arch = target.split('-').next().unwrap();
        let tool = |s: &str| format!("{arch}-w64-mingw32-{s}");
        let path = Command::new(tool("clang"))
            .arg("-print-file-name=libunwind.a")
            .output()
            .unwrap();
        let path = String::from_utf8(path.stdout).unwrap();
        fs::copy(Path::new(path.trim()), out.join("libunwind.a"))
            .expect("static LLVM unwind runtime");
        println!("cargo:rustc-link-search=native={}", out.display());
        assert!(Command::new(tool("windres"))
            .current_dir(&out)
            .args(["-i", "tide.rc", "-O", "coff", "-o", "tide.o"])
            .status()
            .unwrap()
            .success());
        "tide.o"
    } else {
        if !Command::new("rc.exe")
            .current_dir(&out)
            .args(["/nologo", "/fo", "tide.res", "tide.rc"])
            .status()
            .is_ok_and(|s| s.success())
        {
            println!("cargo:warning=Windows SDK rc.exe unavailable, omitting icon");
            return;
        }
        "tide.res"
    };
    println!("cargo:rustc-link-arg-bin=tide={}", out.join(file).display());
}
fn icon() -> Vec<u8> {
    const N: usize = 96;
    let mut buf = vec![0, 0, 1, 0, 1, 0, N as u8, N as u8, 0, 0, 1, 0, 32, 0];
    for n in [
        (40 + N * N * 4 + N * N / 8) as u32,
        22,
        40,
        N as u32,
        2 * N as u32,
        0x200001,
        0,
        0,
        0,
        0,
        0,
        0,
    ] {
        buf.extend(n.to_le_bytes())
    }
    for y in (0..N).rev() {
        for x in 0..N {
            let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
            let d = 23.
                - ((x - 48.).abs() - 25.)
                    .max(0.)
                    .hypot(((y - 48.).abs() - 25.).max(0.));
            let t = 1. - (0.25 * x + 0.75 * y) / 96.;
            let mut rgb = [120. + 135. * t, 46. + 176. * t, 7. + 66. * t];
            for start in [21., 39., 57.] {
                let a = (((x - start) * 18. + (y - 66.) * (-36.)) / 1620.).clamp(0., 1.);
                let delta = (x - start - 18. * a).hypot(y - 66. + 36. * a);
                for v in &mut rgb {
                    *v += (255. - *v) * (6.7 - delta).clamp(0., 1.);
                }
            }
            buf.extend(rgb.map(|v| v as u8));
            buf.push((d.clamp(0., 1.) * 255.) as u8);
        }
    }
    buf.resize(buf.len() + N * N / 8, 0);
    buf
}
