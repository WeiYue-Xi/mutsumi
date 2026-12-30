//! The effects are periodic, deterministic, and applied last.

use super::*;

#[test]
fn automatic_effects_are_periodic_and_deterministic() {
    let start = automatic_effect_values(Duration::ZERO, false);
    let full_cycle = automatic_effect_values(BLINK_PERIOD, false);
    assert_eq!(start.0, Duration::ZERO);
    assert_eq!(full_cycle.0, BLINK_PERIOD);
    assert_eq!(start.1, -1.0);
    assert_eq!(automatic_effect_values(BLINK_CLOSED_DURATION, false).1, 0.0);
    assert_eq!(full_cycle.1, -1.0);
    let reopened = BLINK_PERIOD * 2 + BLINK_CLOSED_DURATION;
    assert_eq!(automatic_effect_values(reopened, false).1, 0.0);
}

#[test]
fn automatic_effects_keep_blink_in_closed_or_open_contract() {
    for millis in (0..=BLINK_PERIOD.as_millis()).step_by(37) {
        let now = Duration::from_millis(u64::try_from(millis).expect("duration fits u64"));
        let (_, blink) = automatic_effect_values(now, false);
        assert!(blink == -1.0 || blink == 0.0);
    }
}

#[test]
fn daydream_suppresses_blink_without_pausing_breath() {
    for ms in [0, 90, 179] {
        let now = BLINK_PERIOD + Duration::from_millis(ms);
        assert_eq!(automatic_effect_values(now, false), (now, -1.0));
        assert_eq!(automatic_effect_values(now, true), (now, 0.0));
    }
}

#[test]
#[ignore = "requires the local Mutsumi model"]
fn mutsumi_daydream_keeps_both_lids_still_through_an_automatic_blink() {
    let catalog = PresetModelCatalog::open(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../model"),
        ModelPackageLimits::default(),
    )
    .unwrap();
    let model = catalog.load(&ModelId::parse("Mutsumi").unwrap()).unwrap();
    let (bootstrap, consumer) = RuntimeRenderer::channel();
    let mut renderer = RuntimeRenderer::start(bootstrap);
    let input = ModelInputSnapshot::default();
    let token = renderer.prepare(1, &model, input).unwrap();
    assert!(renderer.commit(token));
    consumer.take_latest().unwrap();
    let walk = renderer.walk.clone();
    assert!(walk.daydream(
        token.model_generation,
        Some(crate::IdlePose::Desk(Duration::from_millis(1600)))
    ));

    let lashes = ["eyelash_L", "eyelash_R"].map(|name| {
        let model = &renderer.active.as_ref().unwrap().model;
        (name, model.drawable_id(name).unwrap())
    });
    let mut sample = |now| {
        renderer.evaluate(input, now).unwrap();
        let model = &renderer.active.as_ref().unwrap().model;
        let frame = consumer.take_latest().unwrap();
        let eyes = ["ParamEyeLOpen", "ParamEyeROpen"]
            .map(|id| model.parameter_value_by_id(id).unwrap().unwrap());
        (eyes, frame)
    };
    // Hold the head pose fixed and cross the blink boundary by one millisecond.
    let (neutral, before) = sample(BLINK_PERIOD - Duration::from_millis(1));
    let (during, after) = sample(BLINK_PERIOD);
    for (name, id) in lashes {
        let [old, new] = [&before, &after].map(|frame| {
            frame
                .snapshot
                .drawables
                .iter()
                .find(|d| d.id == id)
                .unwrap()
        });
        assert!(old.visible && new.visible && !old.vertices.is_empty());
        assert_eq!(old.vertices.len(), new.vertices.len());
        for (a, b) in old.vertices.iter().zip(&new.vertices) {
            let delta = (a.position[1] - b.position[1]).abs();
            assert!(delta < 0.00001, "{name} jumped by {delta}");
        }
    }
    assert_eq!(during, neutral);
    for ms in [90, 179, 180] {
        assert_eq!(sample(BLINK_PERIOD + Duration::from_millis(ms)).0, neutral);
    }
    assert!(!walk.daydream(token.model_generation, None));
    let (blink, _) = sample(BLINK_PERIOD * 2);
    assert!(blink[0] < neutral[0] && blink[1] < neutral[1]);
    assert_eq!(sample(BLINK_PERIOD * 2 + BLINK_CLOSED_DURATION).0, neutral);
}
