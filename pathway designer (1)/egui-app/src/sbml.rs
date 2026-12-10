//! Future SBML adapters consume and produce the same Rust model as Antimony.
use crate::model::Model;

pub trait SbmlCodec {
    fn read(&self, xml: &str) -> Result<Model, String>;
    fn write(&self, model: &Model) -> Result<String, String>;
}
