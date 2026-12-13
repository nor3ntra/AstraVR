use glam::{Quat,Vec3};
#[derive(Clone,Copy,Debug)]pub struct RigidPose{pub position:Vec3,pub rotation:Quat}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum GrabState{Free,Held{hand:u8}}
#[derive(Clone,Copy,Debug)]pub struct Grabbable{pub state:GrabState,pub local_grip:RigidPose,pub pose:RigidPose,pub linear_velocity:Vec3,pub angular_velocity:Vec3}
impl Grabbable{pub fn grab(&mut self,hand:u8,hand_pose:RigidPose){if hand>1{return;}self.state=GrabState::Held{hand};self.pose=hand_pose;}pub fn update_held(&mut self,hand_pose:RigidPose){if matches!(self.state,GrabState::Held{..}){self.pose=RigidPose{position:hand_pose.position+hand_pose.rotation*self.local_grip.position,rotation:hand_pose.rotation*self.local_grip.rotation};}}pub fn release(&mut self,linear:Vec3,angular:Vec3){if self.state!=GrabState::Free{self.state=GrabState::Free;self.linear_velocity=linear;self.angular_velocity=angular;}}}
