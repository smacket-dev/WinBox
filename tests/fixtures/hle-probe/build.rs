fn main() {
    println!("cargo:rustc-link-arg-cdylib=/DELAYLOAD:winbox-probe-delayed.dll");
    println!("cargo:rustc-link-lib=delayimp");
}
