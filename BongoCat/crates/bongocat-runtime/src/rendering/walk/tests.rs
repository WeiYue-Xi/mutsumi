use super::*;

#[test]
fn only_music_can_hold_the_guitar_past_ten_seconds() {
    let slot = WalkInput::default();
    slot.bind(Some(7), false);
    for pose in [IdlePose::Desk, IdlePose::Guitar, IdlePose::ChairHug] {
        assert!(slot.daydream(7, Some(pose(std::time::Duration::from_millis(9_999)))));
        assert!(!slot.daydream(7, Some(pose(std::time::Duration::from_secs(10)))));
    }
    let elapsed = std::time::Duration::from_secs(3600);
    assert!(!slot.daydream(7, Some(IdlePose::Guitar(elapsed))));
    let music = Some(IdlePose::Music {
        elapsed,
        blend: elapsed,
    });
    assert!(slot.daydream(7, music));
    assert_eq!(slot.sample(7, false), (None, music, [0.; 2]));
    assert!(!slot.daydream(7, None));
    assert_eq!(slot.sample(7, false), (None, None, [0.; 2]));
}

#[test]
fn daydream_only_overrides_a_matching_active_rig_and_resets_on_switch() {
    let slot = WalkInput::default();
    let expired = IdlePose::Garden {
        stage: crate::GardenStage::Water,
        elapsed: crate::DAYDREAM_DURATION,
    };
    let elapsed = Some(IdlePose::Desk(std::time::Duration::from_secs(1)));
    assert!(!slot.daydream(7, elapsed));
    slot.bind(Some(7), false);
    slot.set(WalkSample::new(7, 0.16, 0.25));
    assert!(!slot.daydream(7, Some(expired)));
    assert!(!slot.daydream(6, elapsed));
    assert!(slot.daydream(7, elapsed));
    assert_eq!(slot.sample(7, false), (None, elapsed, [0.; 2]));
    assert_eq!(slot.sample(8, false), (None, None, [0.; 2]));
    slot.bind(Some(8), false);
    assert_eq!(slot.sample(8, false), (None, None, [0.; 2]));
    slot.bind(None, false);
    assert!(!slot.daydream(8, elapsed));
}

#[test]
fn profile_passes_the_planted_foot_and_closes_the_last_step() {
    let mut lead_changes = 0;
    let mut last_lead = false;
    let mut previous: [Option<f32>; 2] = [None; 2];
    for i in 1..1000 {
        let t = f64::from(i) / 1000.0;
        let p = pose(0.66, t, false).profile;
        assert_eq!(p, pose(-0.66, t, true).profile);
        let Some(p) = p else { continue };
        assert!(p.near.lift == 0.0 || p.far.lift == 0.0);
        for (foot, last) in [p.near, p.far].into_iter().zip(&mut previous) {
            let planted = (foot.lift == 0.0).then_some(foot.x + 0.66 * t as f32);
            if let (Some(now), Some(old)) = (planted, *last) {
                assert!((now - old).abs() < 1e-5);
            }
            *last = planted;
        }
        let lead = p.near.x > p.far.x;
        if lead != last_lead {
            lead_changes += 1;
            last_lead = lead;
        }
    }
    assert!(lead_changes >= 5);
    for t in [0.0001, 0.9999] {
        assert!(pose(0.66, t, false).profile.is_none());
    }
    assert!(pose(0.015, 0.5, false).profile.is_none());
}

fn pose(distance: f64, progress: f64, mirror: bool) -> Pose {
    WalkSample::new(7, distance, progress)
        .unwrap()
        .pose(7, mirror)
        .unwrap()
}

#[test]
fn feet_take_turns_and_the_supporting_shoe_stays_planted() {
    // A single pair of steps, expressed in fractions of the square viewport.
    for frame in 1..100 {
        let t = f64::from(frame) / 100.0;
        let p = pose(0.16, t, false);
        let (support, moving, ground) = if frame < 50 {
            (&p.left, &p.right, 0.0)
        } else {
            (&p.right, &p.left, 0.16)
        };
        assert_eq!(support.lift, 0.0);
        assert!((support.x + 0.16 * t as f32 - ground).abs() < 1e-6);
        assert!(p.left.x <= p.right.x);
        if frame != 50 {
            assert!(moving.lift > 0.0);
        }
    }
}

#[test]
fn direction_and_model_mirror_agree_and_turns_finish_at_rest() {
    let forward = pose(0.16, 0.25, false);
    let backward = pose(-0.16, 0.25, false);
    assert_eq!(pose(0.16, 0.25, true), backward);
    assert_eq!(forward.right.lift, backward.left.lift);
    assert_eq!(forward.left.x, -backward.right.x);
    assert!(forward.look > 0.0 && backward.look < 0.0);
    assert!(forward.swing < 0.0 && backward.swing > 0.0);
    assert!(pose(0.16, 0.75, false).swing > 0.0);
    for t in [0.0, 1.0, f64::NAN] {
        assert!(WalkSample::new(7, 0.16, t).is_none());
    }
    for length in [0.001, 0.16, 0.54, 1.255] {
        let end = pose(length, 1.0 - 1e-8, false);
        assert!(end.left.x.abs() + end.right.x.abs() + end.look.abs() < 1e-5);
    }
    assert!(
        WalkSample::new(7, 0.16, 0.25)
            .unwrap()
            .pose(8, false)
            .is_none()
    );
}

#[test]
fn newer_samples_replace_previous_steps_and_stopping_clears_the_pose() {
    let slot = WalkInput::default();
    let window = slot.clone();
    for invalid in [0.0, f64::NAN, f64::INFINITY, f64::MAX] {
        assert!(WalkSample::new(7, invalid, 0.25).is_none());
    }
    window.set(WalkSample::new(7, 0.16, 0.25));
    window.set(WalkSample::new(7, -0.16, 0.75));
    assert_eq!(slot.sample(7, false).0, Some(pose(-0.16, 0.75, false)));
    assert_eq!(slot.sample(8, false).0, None);
    window.set(None);
    assert_eq!(slot.sample(7, false).0, None);
}
