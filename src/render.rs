#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum Upscaler{Off,Fsr4,Fsr3Fallback}
#[derive(Clone,Copy,Debug)]pub struct RenderConfig{pub width:u32,pub height:u32,pub view_count:u8,pub deferred:bool,pub foveation:bool,pub upscaler:Upscaler}
impl Default for RenderConfig{fn default()->Self{Self{width:0,height:0,view_count:2,deferred:true,foveation:true,upscaler:Upscaler::Off}}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]pub enum RuntimeFeature{VulkanEnable2,CompositionDepth,EyeGaze,QuadViews,DynamicFoveation}
#[derive(Clone,Debug,Default)]pub struct RuntimeCaps{pub vulkan:bool,pub features:Vec<RuntimeFeature>}
impl RuntimeCaps{pub fn supports(&self,f:RuntimeFeature)->bool{self.features.contains(&f)}}
