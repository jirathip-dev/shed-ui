use crate::rig::{rig, rows};
use crate::sites::site;
use shed_ui_core::{Reply, WriteCall};

#[test]
fn a_recording_is_written_down_by_the_chosen_service_and_forgotten() {
    let rig = rig();
    let kept = || {
        rig.runtime
            .block_on(rig.session.upload("Dictation.wav", b"sound".to_vec()))
            .unwrap()
    };
    let hear = |upload: &str| {
        rig.session.call(WriteCall::Hear {
            upload: upload.into(),
            language: "de-DE".into(),
        })
    };
    let why = hear(&kept()).unwrap_err().to_string();
    assert!(why.contains("Choose a speech service"), "{why}");
    let (web, asked) = site(
        &rig,
        &[("POST /v1/audio/transcriptions", "{\"text\": \" Fix the lamp \"}")],
    );
    let address = format!("{web}/v1/");
    let service = [("kind", "own"), ("address", address.as_str()), ("key", "s3cret")];
    rig.act("speech.service", &service).unwrap();
    rig.act("speech.words", &[("words", "Lamp\nHall")]).unwrap();
    let upload = kept();
    let text = "Fix the lamp".to_owned();
    assert_eq!(hear(&upload).unwrap(), Reply::Text { text });
    assert!(rig.runtime.block_on(rig.session.download(&upload)).is_err());
    let said = asked.lock().unwrap().join("\n");
    for part in [
        "whisper-1",
        "\r\n\r\nde\r\n",
        "Lamp, Hall",
        "\r\n\r\nsound\r\n",
        "Bearer s3cret",
    ] {
        assert!(said.contains(part), "{part} in {said}");
    }
    let shown = format!("{:?}", rig.page("speech"));
    assert!(shown.contains("whisper-1") && shown.contains("127.0.0.1") && !shown.contains("s3cret"));
    rig.act("speech.forget", &[]).unwrap();
    assert!(rows(&rig.page("speech")).iter().any(|r| r.title == "No service"));
}

#[test]
fn a_speech_service_needs_its_key_and_a_safe_address() {
    let rig = rig();
    let set = |args: &[(&str, &str)]| rig.act("speech.service", args);
    assert!(set(&[("kind", "openai")]).is_err());
    assert!(set(&[("kind", "own"), ("address", "http://speech.example.com")]).is_err());
    set(&[("kind", "openai"), ("key", "one")]).unwrap();
    set(&[("kind", "openai"), ("model", "whisper-1")]).unwrap();
    assert!(set(&[("kind", "groq")]).is_err());
    let page = format!("{:?}", rig.page("speech"));
    assert!(page.contains("whisper-1") && page.contains("OpenAI"));
}
