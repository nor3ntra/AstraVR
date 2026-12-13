use glam::Vec3;
#[derive(Clone,Copy,Debug)]pub struct Contact{pub point:Vec3,pub normal:Vec3,pub distance:f32}
pub trait WorldQuery{fn sweep_capsule(&self,from:Vec3,to:Vec3,radius:f32,half_height:f32)->Option<Contact>;fn ground_probe(&self,origin:Vec3,max_distance:f32)->Option<Contact>;}
#[derive(Clone,Copy,Debug)]pub struct BodyConfig{pub radius:f32,pub half_height:f32,pub skin:f32}
impl Default for BodyConfig{fn default()->Self{Self{radius:0.22,half_height:0.72,skin:0.015}}}
#[derive(Clone,Copy,Debug,Default)]pub struct BodyState{pub position:Vec3,pub velocity:Vec3,pub grounded:bool}
pub fn move_body<W:WorldQuery>(world:&W,state:&mut BodyState,delta:Vec3,cfg:BodyConfig){let target=state.position+delta;if let Some(hit)=world.sweep_capsule(state.position,target,cfg.radius,cfg.half_height){let n=hit.normal.normalize_or_zero();state.position=hit.point+n*(cfg.radius+cfg.skin);let into=state.velocity.dot(n);if into<0.0{state.velocity-=n*into;}}else{state.position=target;}state.grounded=world.ground_probe(state.position,0.08).is_some();}
pub fn snap_foot<W:WorldQuery>(world:&W,desired:Vec3,probe:f32)->Option<(Vec3,Vec3)>{world.ground_probe(desired,probe).map(|h|(h.point,h.normal.normalize_or_zero()))}
