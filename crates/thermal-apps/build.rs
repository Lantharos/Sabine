fn main() {
    println!("cargo:rerun-if-env-changed=THERMAL_ENV");
    println!("cargo:rustc-check-cfg=cfg(thermal_production_build)");
    if std::env::var("THERMAL_ENV").as_deref() == Ok("production") {
        println!("cargo:rustc-cfg=thermal_production_build");
    }
}
