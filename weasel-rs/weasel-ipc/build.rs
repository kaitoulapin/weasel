#[path = "../version.rs"]
mod version;

fn main() {
    version::check();
    #[cfg(feature = "render-protocol")]
    {
        const SCHEMA: &str = "proto/render.proto";
        println!("cargo:rerun-if-changed={SCHEMA}");
        let descriptors =
            protox::compile([SCHEMA], ["proto"]).expect("compile render protobuf schema");
        let mut config = prost_build::Config::new();
        config.boxed(".rabbit.render.v1.Envelope.payload.snapshot");
        config
            .compile_fds(descriptors)
            .expect("generate Rust render messages");
    }
}
