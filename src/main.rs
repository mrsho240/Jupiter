use std::{env, error::Error, fs};
use wc3::model::mdl::Read as _;
use wc3::model::{visit_model, DynamicModel, Model, ModelVersion};

fn main() -> Result<(), Box<dyn Error>> {
    let path = env::args().nth(1).ok_or("usage: wc3-viewer <model.mdx>")?;
    let model = load(&path)?;
    visit_model!(&model, |typed| dump(typed));
    Ok(())
}

fn load(path: &str) -> Result<DynamicModel, Box<dyn Error>> {
    let bytes = fs::read(path)?;
    if bytes.starts_with(b"MDLX") {
        // ไฟล์ .mdx (binary)
        Ok(DynamicModel::decode_mdx(&bytes, 800)?)
    } else {
        // ไฟล์ .mdl (ข้อความ)
        let source = std::str::from_utf8(&bytes)?;
        DynamicModel::decode_mdl(source)
            .map_err(|e| e.diagnostic(source).to_string().into())
    }
}

fn dump<V: ModelVersion>(model: &Model<V>) {
    println!("Version: {}", model.version());
    if let Some(info) = model.model_info() {
        println!("Name: {}", info.name.text());
    }
    let geosets = model.geosets();
    let vertices: usize = geosets.iter().map(|g| g.vertices().len()).sum();
    println!("Geosets: {}", geosets.len());
    println!("Vertices: {vertices}");
    for (i, seq) in model.sequences().iter().enumerate() {
        println!("Animation {i}: {}", seq.name.text());
    }
}