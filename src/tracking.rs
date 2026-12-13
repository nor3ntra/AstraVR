use glam::{Quat,Vec3}; use serde::{Deserialize,Serialize};
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,Serialize,Deserialize)] pub enum Joint{Head,Chest,Pelvis,LeftHand,RightHand,LeftFoot,RightFoot,LeftElbow,RightElbow,LeftKnee,RightKnee}
#[derive(Clone,Copy,Debug,Serialize,Deserialize)] pub struct Pose{pub position:Vec3,pub rotation:Quat,pub confidence:f32}
impl Pose{pub fn valid(self)->bool{self.confidence.is_finite()&&self.confidence>0.0&&self.position.is_finite()}}
#[derive(Clone,Debug,Default)] pub struct TrackingFrame{pub timestamp_ns:u64,pub joints:Vec<(Joint,Pose)>}
impl TrackingFrame{pub fn get(&self,joint:Joint)->Option<Pose>{self.joints.iter().find(|(j,p)|*j==joint&&p.valid()).map(|(_,p)|*p)}}
