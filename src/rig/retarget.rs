//! Convert animation clips made for the RIG_X rig convention into RIG_Y clips.
//!
//! Both conventions have the same joints and hierarchy; only each joint's rest
//! orientation differs (bones along local +X vs +Y) and the finger joints are named differently.
//! So a joint's frame in Y is its frame in X turned by a fixed rotation `C = Rx⁻¹ · Ry` (world
//! rest rotations), and a local rotation key `q` of joint `j` with parent `p` becomes
//! `C_p⁻¹ · q · C_j`, a translation key `C_p⁻¹ · t`. Nothing is approximated, apart from
//! resampling the converted curves at [`SAMPLE_RATE`].

use bevy::animation::{animated_field, AnimationClip, AnimationTargetId, VariableCurve};
use bevy::animation::animation_curves::{AnimatableCurve, AnimatableProperty, AnimationCurve};
use bevy::curve::{ConstantCurve, Interval, SampleAutoCurve};
use bevy::math::{Quat, Vec3};
use bevy::prelude::{Name, Transform};

use super::{reference_world, RigJoint, JOINTS, RIG_X};
use crate::plugin::ANIMATION_ROOT;

/// Samples per second of converted curves (animation clips are often keyed at 30 or 60 fps).
pub const SAMPLE_RATE: f32 = 60.0;

/// Per joint (same index in both tables): `C = Rx⁻¹ · Ry`, the turn from the X to the Y frame.
pub fn x_to_y_offsets() -> Vec<Quat> {
    let (_, rx) = reference_world(RIG_X);
    let (_, ry) = reference_world(JOINTS);
    rx.iter().zip(&ry).map(|(x, y)| (x.inverse() * *y).normalize()).collect()
}

/// A joint's local rotation in a RIG_X pose, as a RIG_Y local rotation.
pub fn x_to_y_rotation(offsets: &[Quat], joint: usize, q: Quat) -> Quat {
    (parent_offset(offsets, joint).inverse() * q * offsets[joint]).normalize()
}

/// A joint's local translation in a RIG_X pose, as a RIG_Y local translation.
pub fn x_to_y_translation(offsets: &[Quat], joint: usize, t: Vec3) -> Vec3 {
    parent_offset(offsets, joint).inverse() * t
}

fn parent_offset(offsets: &[Quat], joint: usize) -> Quat {
    JOINTS[joint].parent.map_or(Quat::IDENTITY, |p| offsets[p])
}

/// Animation target ids of the joints of a rig table, as Bevy's glTF loader names them
/// (`RootNode/Root/Hips/…`, the layout of common humanoid glTF files and generated characters).
fn target_ids(table: &[RigJoint]) -> Vec<AnimationTargetId> {
    (0..table.len())
        .map(|mut i| {
            let mut path = vec![table[i].name];
            while let Some(p) = table[i].parent {
                path.push(table[p].name);
                i = p;
            }
            path.push(ANIMATION_ROOT);
            AnimationTargetId::from_names(path.iter().rev().map(|n| Name::new(*n)).collect::<Vec<_>>().iter())
        })
        .collect()
}

/// A clip made for RIG_X characters, converted to play on generated (RIG_Y) characters.
///
/// Joint rotation and translation tracks are converted and moved to the RIG_Y joint names;
/// scale tracks, tracks of other targets (props, cameras) and events are kept as they are.
/// Convert once when the clip has loaded, not every frame.
pub fn retarget_x_clip(clip: &AnimationClip) -> AnimationClip {
    let offsets = x_to_y_offsets();
    let (x_ids, y_ids) = (target_ids(RIG_X), target_ids(JOINTS));
    let rotation = animated_field!(Transform::rotation);
    let translation = animated_field!(Transform::translation);
    let mut out = clip.clone();
    for (j, x_id) in x_ids.iter().enumerate() {
        let Some(curves) = out.curves_mut().remove(x_id) else { continue };
        let converted = curves
            .into_iter()
            .map(|c| {
                if c.0.evaluator_id() == rotation.evaluator_id() {
                    bake(&*c.0, rotation.clone(), |q: Quat| x_to_y_rotation(&offsets, j, q))
                } else if c.0.evaluator_id() == translation.evaluator_id() {
                    bake(&*c.0, translation.clone(), |t: Vec3| x_to_y_translation(&offsets, j, t))
                } else {
                    c
                }
            })
            .collect();
        out.curves_mut().insert(y_ids[j], converted);
    }
    out
}

/// Resample `curve`, mapping every value through `f`.
fn bake<P, T>(curve: &dyn AnimationCurve, property: P, f: impl Fn(T) -> T) -> VariableCurve
where
    P: AnimatableProperty<Property = T> + Clone + Send + Sync + 'static,
    T: bevy::animation::animatable::Animatable + bevy::math::StableInterpolate + bevy::reflect::Reflectable + bevy::reflect::FromReflect + Copy + std::fmt::Debug,
{
    let sample = |t: f32| f(*curve.sample_clamped(t).downcast::<T>().expect("curve value type matches its property"));
    let domain = curve.domain();
    if domain.is_bounded() && domain.length() > 0.0 {
        let n = (domain.length() * SAMPLE_RATE).ceil() as usize + 1;
        let samples: Vec<T> = (0..n).map(|i| sample(domain.start() + domain.length() * i as f32 / (n - 1) as f32)).collect();
        if let Ok(c) = SampleAutoCurve::new(domain, samples) {
            return VariableCurve::new(AnimatableCurve::new(property, c));
        }
    }
    let t = if domain.has_finite_start() { domain.start() } else { 0.0 };
    VariableCurve::new(AnimatableCurve::new(property, ConstantCurve::new(Interval::EVERYWHERE, sample(t))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::curve::UnevenSampleAutoCurve;

    #[test]
    fn tables_line_up() {
        assert_eq!(RIG_X.len(), JOINTS.len());
        for (x, y) in RIG_X.iter().zip(JOINTS) {
            assert_eq!(x.parent, y.parent, "{} / {}", x.name, y.name);
            let base = |n: &str| n.trim_end_matches("_L").trim_end_matches("_R").trim_end_matches("_1").to_string();
            assert_eq!(base(x.name), base(y.name));
        }
    }

    fn some_pose(i: usize) -> Quat {
        let f = i as f32;
        Quat::from_euler(bevy::math::EulerRot::XYZ, (f * 1.3).sin() * 0.6, (f * 0.7).cos() * 0.5, (f * 2.1).sin() * 0.4)
    }

    /// World joint rotations and bone directions of a posed rig table.
    fn posed(table: &[RigJoint], local: &[Quat]) -> (Vec<Quat>, Vec<Vec3>) {
        let mut rot = vec![Quat::IDENTITY; table.len()];
        let mut pos = vec![Vec3::ZERO; table.len()];
        for (i, j) in table.iter().enumerate() {
            let p = j.parent.map_or((Quat::IDENTITY, Vec3::ZERO), |p| (rot[p], pos[p]));
            pos[i] = p.1 + p.0 * Vec3::from_array(j.t);
            rot[i] = p.0 * local[i];
        }
        let dirs = (0..table.len()).map(|i| table[i].parent.map_or(Vec3::ZERO, |p| (pos[i] - pos[p]).normalize_or_zero())).collect();
        (rot, dirs)
    }

    #[test]
    fn converted_pose_matches() {
        let offsets = x_to_y_offsets();
        // A RIG_X pose: every joint turned away from its rest rotation.
        let x: Vec<Quat> = RIG_X.iter().enumerate().map(|(i, j)| Quat::from_array(j.r).normalize() * some_pose(i)).collect();
        let y: Vec<Quat> = (0..x.len()).map(|i| x_to_y_rotation(&offsets, i, x[i])).collect();
        let (rx, dx) = posed(RIG_X, &x);
        let (ry, dy) = posed(JOINTS, &y);
        let rest = |t: &[RigJoint]| posed(t, &t.iter().map(|j| Quat::from_array(j.r).normalize()).collect::<Vec<_>>()).1;
        let (rest_x, rest_y) = (rest(RIG_X), rest(JOINTS));
        for i in 1..x.len() {
            // Same pose: every bone points the same way (up to the small rest-curl differences
            // of some finger joints between the two reference rigs, which stay as they are).
            let rest_angle = rest_x[i].angle_between(rest_y[i]);
            let angle = dx[i].angle_between(dy[i]);
            assert!((angle - rest_angle).abs() < 1e-3, "{}: {angle} vs rest {rest_angle}", JOINTS[i].name);
            assert!(rest_angle < 0.35, "{}: rest differs by {rest_angle}", JOINTS[i].name);
        }
        // Every joint frame differs by its offset.
        for i in 0..x.len() {
            assert!((rx[i] * offsets[i]).angle_between(ry[i]) < 1e-3, "{}", JOINTS[i].name);
        }
        // The rest pose maps onto the rest pose.
        for (i, j) in RIG_X.iter().enumerate() {
            let r = x_to_y_rotation(&offsets, i, Quat::from_array(j.r));
            assert!(r.angle_between(Quat::from_array(JOINTS[i].r).normalize()) < 1e-3, "{}", j.name);
        }
    }

    #[test]
    fn clip_tracks_move_to_y_rig_joints() {
        let offsets = x_to_y_offsets();
        let (x_ids, y_ids) = (target_ids(RIG_X), target_ids(JOINTS));
        let thumb = JOINTS.iter().position(|j| j.name == "Thumb_01_1").unwrap();
        let hips = JOINTS.iter().position(|j| j.name == "Hips").unwrap();
        let (a, b) = (Quat::from_rotation_z(0.3), Quat::from_rotation_x(-0.8));
        let mut clip = AnimationClip::default();
        clip.add_curve_to_target(
            x_ids[thumb],
            AnimatableCurve::new(animated_field!(Transform::rotation), UnevenSampleAutoCurve::new([(0.0, a), (1.0, b)]).unwrap()),
        );
        clip.add_curve_to_target(
            x_ids[hips],
            AnimatableCurve::new(animated_field!(Transform::translation), UnevenSampleAutoCurve::new([(0.0, Vec3::X), (1.0, Vec3::Y)]).unwrap()),
        );
        let out = retarget_x_clip(&clip);
        assert!(out.curves_for_target(x_ids[thumb]).is_none());
        let rot = &out.curves_for_target(y_ids[thumb]).unwrap()[0];
        let got = *rot.0.sample_clamped(0.5).downcast::<Quat>().unwrap();
        let want = x_to_y_rotation(&offsets, thumb, a.slerp(b, 0.5));
        assert!(got.angle_between(want) < 1e-4);
        // Hips keeps its name: same target, converted translation.
        let tr = &out.curves_for_target(y_ids[hips]).unwrap()[0];
        let got = *tr.0.sample_clamped(1.0).downcast::<Vec3>().unwrap();
        assert!(got.distance(x_to_y_translation(&offsets, hips, Vec3::Y)) < 1e-5);
    }
}
