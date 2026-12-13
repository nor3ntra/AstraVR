use glam::Vec3; use serde::{Deserialize,Serialize};
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)] pub struct BoneId(pub u16);
#[derive(Clone,Debug,Serialize,Deserialize)] pub struct Bone{pub id:BoneId,pub parent:Option<BoneId>,pub bind_local:Vec3,pub length:f32}
#[derive(Clone,Debug,Default,Serialize,Deserialize)] pub struct AvatarRig{pub bones:Vec<Bone>,pub head:Option<BoneId>,pub pelvis:Option<BoneId>,pub hands:[Option<BoneId>;2],pub feet:[Option<BoneId>;2]}
#[derive(Clone,Copy,Debug)] pub struct SegmentSolution{pub joint:Vec3,pub end:Vec3}
/// Two-bone IK uses avatar bind-pose lengths, not player proportions.
pub fn solve_two_bone(root:Vec3,target:Vec3,pole:Vec3,upper:f32,lower:f32)->Option<SegmentSolution>{if !upper.is_finite()||!lower.is_finite()||upper<=0.0||lower<=0.0{return None;}let delta=target-root;let raw=delta.length();if raw<1e-5{return None;}let d=raw.clamp((upper-lower).abs()+1e-4,upper+lower-1e-4);let dir=delta/raw;let pv=pole-root;let perp=(pv-dir*pv.dot(dir)).normalize_or_zero();if perp.length_squared()<1e-6{return None;}let along=(upper*upper+d*d-lower*lower)/(2.0*d);let h=(upper*upper-along*along).max(0.0).sqrt();Some(SegmentSolution{joint:root+dir*along+perp*h,end:root+dir*d})}
pub fn avatar_scale(bind_height:f32,requested_height:f32)->Option<f32>{(bind_height.is_finite()&&requested_height.is_finite()&&bind_height>0.01&&requested_height>0.01).then_some(requested_height/bind_height)}
#[cfg(test)]mod tests{use super::*;#[test]fn scale_is_avatar_relative(){assert_eq!(avatar_scale(2.0,1.0),Some(0.5));}#[test]fn ik_is_finite(){let s=solve_two_bone(Vec3::ZERO,Vec3::X,Vec3::Y,0.7,0.7).unwrap();assert!(s.joint.is_finite());}}
