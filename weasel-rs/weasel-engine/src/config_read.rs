//! Shared read-only configuration contract for frontend snapshots and native schemas.
use rime_api::{
    Config, ConfigEntry,
    errors::{Error, Result},
};
use std::ffi::CStr;
use weasel_config::frontend_snapshot::Node;

pub trait ConfigRead {
    fn string(&self, key: &str) -> Result<Option<String>>;
    fn integer(&self, key: &str) -> Result<Option<i32>>;
    fn boolean(&self, key: &str) -> Result<Option<bool>>;
    fn map_entries(&self, key: &str) -> Result<Option<Vec<ConfigEntry>>>;
    fn list_entries(&self, key: &str) -> Result<Option<Vec<ConfigEntry>>>;
    fn is_map(&self, key: &str) -> Result<bool>;
    fn integer_cstr(&self, key: &CStr) -> Result<Option<i32>> {
        self.integer(key.to_str().map_err(Error::InvalidConfigUtf8)?)
    }
    fn boolean_cstr(&self, key: &CStr) -> Result<Option<bool>> {
        self.boolean(key.to_str().map_err(Error::InvalidConfigUtf8)?)
    }
    fn is_map_cstr(&self, key: &CStr) -> Result<bool> {
        self.is_map(key.to_str().map_err(Error::InvalidConfigUtf8)?)
    }
}

impl ConfigRead for Config<'_> {
    fn string(&self, key: &str) -> Result<Option<String>> {
        Config::string(self, key)
    }
    fn integer(&self, key: &str) -> Result<Option<i32>> {
        Config::integer(self, key)
    }
    fn boolean(&self, key: &str) -> Result<Option<bool>> {
        Config::boolean(self, key)
    }
    fn map_entries(&self, key: &str) -> Result<Option<Vec<ConfigEntry>>> {
        Config::map_entries(self, key)
    }
    fn list_entries(&self, key: &str) -> Result<Option<Vec<ConfigEntry>>> {
        Config::list_entries(self, key)
    }
    fn is_map(&self, key: &str) -> Result<bool> {
        Config::is_map(self, key)
    }
    fn integer_cstr(&self, key: &CStr) -> Result<Option<i32>> {
        Config::integer_cstr(self, key)
    }
    fn boolean_cstr(&self, key: &CStr) -> Result<Option<bool>> {
        Config::boolean_cstr(self, key)
    }
    fn is_map_cstr(&self, key: &CStr) -> Result<bool> {
        Config::is_map_cstr(self, key)
    }
}

fn child_path(parent: &str, child: &str) -> String {
    if parent.is_empty() || parent == "/" {
        child.into()
    } else {
        format!("{}/{child}", parent.trim_end_matches('/'))
    }
}
impl ConfigRead for Node {
    fn string(&self, key: &str) -> Result<Option<String>> {
        Ok(self.get(key).and_then(Node::as_str).map(str::to_owned))
    }
    fn integer(&self, key: &str) -> Result<Option<i32>> {
        Ok(self.get(key).and_then(Node::as_i32))
    }
    fn boolean(&self, key: &str) -> Result<Option<bool>> {
        Ok(self.get(key).and_then(Node::as_bool))
    }
    fn map_entries(&self, key: &str) -> Result<Option<Vec<ConfigEntry>>> {
        Ok(self.get(key).and_then(Node::as_map).map(|map| {
            map.keys()
                .map(|child| ConfigEntry {
                    key: Some(child.clone()),
                    path: child_path(key, child),
                })
                .collect()
        }))
    }
    fn list_entries(&self, key: &str) -> Result<Option<Vec<ConfigEntry>>> {
        Ok(self.get(key).and_then(Node::as_list).map(|list| {
            (0..list.len())
                .map(|index| ConfigEntry {
                    key: None,
                    path: child_path(key, &format!("@{index}")),
                })
                .collect()
        }))
    }
    fn is_map(&self, key: &str) -> Result<bool> {
        Ok(self.get(key).and_then(Node::as_map).is_some())
    }
}
