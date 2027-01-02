use crate::assets::domain::asset_normalization::{AssetJsonObject, AssetJsonValue};
use erpx_platform_shared_server::public::BusinessError;
use erpx_workflow_server::public::source_ordered_json::{
    SourceOrderedJson, SourceOrderedObject, SourceOrderedObjectValue, SourceOrderedValue,
};

impl<'a> AssetJsonValue<'a> for SourceOrderedValue<'a> {
    fn kind(&self) -> &'static str {
        SourceOrderedValue::kind(self)
    }
    fn is_object(&self) -> bool {
        SourceOrderedValue::is_object(self)
    }
    fn property(&self, key: &str) -> Option<Self> {
        SourceOrderedValue::property(self, key)
    }
    fn utf16(&self) -> Option<&'a [u16]> {
        SourceOrderedValue::utf16(self)
    }
    fn number(&self) -> Option<f64> {
        SourceOrderedValue::number(self)
    }
    fn boolean(&self) -> Option<bool> {
        SourceOrderedValue::boolean(self)
    }
}

impl<'a> AssetJsonObject<'a> for SourceOrderedObject<'a> {
    type Value = SourceOrderedValue<'a>;
    fn new() -> Self {
        SourceOrderedObject::new()
    }
    fn push_utf16(&mut self, key: &str, value: Vec<u16>) -> Result<(), BusinessError> {
        self.push(key, SourceOrderedObjectValue::Utf16(value))
    }
    fn push_value(&mut self, key: &str, value: Self::Value) -> Result<(), BusinessError> {
        self.push(key, SourceOrderedObjectValue::Borrowed(value))
    }
    fn stringify(self) -> String {
        SourceOrderedObject::stringify(&self)
    }
}

pub fn normalize_asset_input(raw: &SourceOrderedJson) -> Result<String, BusinessError> {
    crate::assets::domain::asset_normalization::normalize_asset_input::<
        SourceOrderedValue<'_>,
        SourceOrderedObject<'_>,
    >(raw.root())
}
