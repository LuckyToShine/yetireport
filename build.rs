use slint_build::{CompilerConfiguration, DefaultTranslationContext};

fn main() {
    // Same setup as yetiwelcome and yetinanny: fixed light style (the brand palette is
    // light-only), Spanish source strings in the .slint file, English .po from lang/ compiled
    // into the binary.
    let config = CompilerConfiguration::new()
        .with_style("fluent-light".into())
        .with_bundled_translations("lang")
        .with_default_translation_context(DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/yetireport.slint", config).expect("ui/yetireport.slint");
}
