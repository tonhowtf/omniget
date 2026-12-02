//! 真的装一次语音识别、转一段话（手动跑，默认跳过：要联网，下组件约 60 MB、tiny 模型约 75 MB，免费）。
//! 用临时的测试数据目录，不碰正在用的 OmniGet：
//!
//! OMNIGET_LIVE_SPEECH=<一段说英文的 wav/mp3> cargo test -p omniget-mobile-core --test whisper_live -- --ignored --nocapture
//!
//! 走的是界面「安装」同一个函数（建环境 → 查 pip → pip 装组件 → 试运行组件 → 下模型），再用素材库「语音转文字」同一个函数转写。
//! 想测系统 Python 3.9 那条路（issue #3）时，在 PATH 里只留系统目录、把 Homebrew 的 python3.1x 挪开再跑。

use omniget_mobile_core::{Core, Options, Paths};

#[tokio::test]
#[ignore]
async fn install_and_transcribe() {
    let Some(speech) = std::env::var("OMNIGET_LIVE_SPEECH").ok().filter(|v| !v.is_empty()) else {
        return eprintln!("skip: 设 OMNIGET_LIVE_SPEECH=<一段说英文的音频>");
    };
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::portable(dir.path());
    paths.ensure().unwrap();
    std::fs::write(paths.settings(), br#"{"autoUpdate": false}"#).unwrap();
    let core = Core::open(Options { paths: paths.clone(), sidecar_dir: None, restore: false }).await.unwrap();
    let py = core
        .install_whisper("tiny", |p, note, _| eprintln!("安装 {:>3.0}% {note}", p * 100.0))
        .await
        .unwrap_or_else(|e| panic!("装不上：{e:#}"));
    eprintln!("用的 Python：{}", py.display());
    let cfg = std::fs::read_to_string(dir.path().join("data/venv/pyvenv.cfg")).unwrap_or_default();
    eprintln!("{cfg}");
    let (cues, lang) = omniget_mobile_core::subtitle::whisper(&core, std::path::Path::new(&speech), None, "tiny", |_| {})
        .await
        .unwrap_or_else(|e| panic!("转不出来：{e:#}"));
    let text: Vec<&str> = cues.iter().map(|c| c.text.as_str()).collect();
    eprintln!("语言 {lang}：{}", text.join(" / "));
    assert_eq!(lang, "en");
    assert!(text.join(" ").to_lowercase().contains("open source"), "{text:?}");
}
