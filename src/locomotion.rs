use glam::Vec3;
#[derive(Clone,Copy,Debug)]pub struct Contact{pub point:Vec3,pub normal:Vec3,pub distance:f32}
pub trait WorldQuery{fn sweep_capsule(&self,from:Vec3,to:Vec3,radius:f32,half_height:f32)->Option<Contact>;fn ground_probe(&self,origin:Vec3,max_distance:f32)->Option<Contact>;}
#[derive(Clone,Copy,Debug)]pub struct BodyConfig{pub radius:f32,pub half_height:f32,pub skin:f32}
impl Default for BodyConfig{fn default()->Self{Self{radius:0.22,half_height:0.72,skin:0.015}}}
#[derive(Clone,Copy,Debug,Default)]pub struct BodyState{pub position:Vec3,pub velocity:Vec3,pub grounded:bool}
pub fn move_body<W:WorldQuery>(world:&W,state:&mut BodyState,delta:Vec3,cfg:BodyConfig){let target=state.position+delta;if let Some(hit)=world.sweep_capsule(state.position,target,cfg.radius,cfg.half_height){let n=hit.normal.normalize_or_zero();state.position=hit.point+n*(cfg.radius+cfg.skin);let into=state.velocity.dot(n);if into<0.0{state.velocity-=n*into;}}else{state.position=target;}state.grounded=world.ground_probe(state.position,0.08).is_some();}
pub fn snap_foot<W:WorldQuery>(world:&W,desired:Vec3,probe:f32)->Option<(Vec3,Vec3)>{world.ground_probe(desired,probe).map(|h|(h.point,h.normal.normalize_or_zero()))}

/// Hand anchors used by physical climbing. Contact points must come from a world collision query.
#[derive(Clone, Copy, Debug, Default)]
pub struct ClimbAnchors {
    pub hands: [Option<Vec3>; 2],
}

/// Convert anchored hand motion into a bounded player-body translation.
/// The caller supplies hand positions, grip values, and contact points queried from the world.
pub fn step_climbing(
    anchors: &mut ClimbAnchors,
    hand_positions: [Option<Vec3>; 2],
    contact_points: [Option<Vec3>; 2],
    grip_values: [f32; 2],
    dt: f32,
    max_speed: f32,
) -> Vec3 {
    if !dt.is_finite() || dt <= 0.0 || !max_speed.is_finite() || max_speed <= 0.0 {
        return Vec3::ZERO;
    }

    let mut corrections = [Vec3::ZERO; 2];
    let mut active = 0usize;
    for hand in 0..2 {
        let grip = grip_values[hand];
        if !grip.is_finite() || grip < 0.55 {
            anchors.hands[hand] = None;
            continue;
        }

        let Some(hand_position) = hand_positions[hand].filter(|p| p.is_finite()) else {
            anchors.hands[hand] = None;
            continue;
        };

        if anchors.hands[hand].is_none() {
            anchors.hands[hand] = contact_points[hand].filter(|p| p.is_finite());
        }

        if let Some(anchor) = anchors.hands[hand] {
            corrections[hand] = anchor - hand_position;
            active += 1;
        }
    }

    if active == 0 {
        return Vec3::ZERO;
    }

    let correction = (corrections[0] + corrections[1]) / active as f32;
    let max_distance = max_speed * dt;
    let length = correction.length();
    if length > max_distance && length > 1.0e-6 {
        correction * (max_distance / length)
    } else {
        correction
    }
}
