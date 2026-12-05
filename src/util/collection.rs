//! [`Collection`], Eris's `Collection`: a map keyed by id holding one kind of structure, in
//! insertion order, with an optional size limit.

use std::fmt;
use std::hash::Hash;
use std::sync::{Arc, Mutex, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::error::Error;

/// A structure that a [`Collection`] can hold.
pub trait Cached: Clone + Send + Sync + 'static {
    /// The id type of the structure.
    type Key: Copy + Eq + Hash + fmt::Debug + fmt::Display + Send + Sync + 'static;

    /// The Eris class name, for [`Collection`]'s string form.
    const NAME: &'static str;

    /// The id of this item.
    fn key(&self) -> Self::Key;
}

/// A structure built from a raw Discord payload, as Eris's `new BaseObject(data, extra)`.
pub trait FromPayload: Cached {
    /// The extra argument the structure needs (the client, the guild...).
    type Ctx<'a>: Copy;

    /// The id of a raw payload, or `None` when it has none.
    fn key_of(data: &Value) -> Option<Self::Key>;

    /// Builds the structure from a payload (Eris's constructor, which may throw).
    fn build(data: &Value, ctx: Self::Ctx<'_>) -> Result<Self, Error>;

    /// Applies a partial payload to the structure (Eris's `update`).
    fn apply(&mut self, data: &Value, ctx: Self::Ctx<'_>);
}

/// A structure with a JSON form (Eris's `toJSON`).
pub trait ToJson {
    /// The JSON form of the structure.
    fn to_json(&self) -> Value;
}

/// What runs after an item is changed in place (see [`Collection::on_update`]).
type UpdateHook<V> = Arc<dyn Fn(&Arc<V>) + Send + Sync>;

struct Inner<V: Cached> {
    map: IndexMap<V::Key, Arc<V>>,
    on_update: Option<UpdateHook<V>>,
}

struct Shared<V: Cached> {
    items: RwLock<Inner<V>>,
    /// Outside the items' lock: reading the limit never waits for it, so code running while the
    /// collection is locked (the closure of [`Collection::modify`]) may still read it.
    limit: Mutex<Option<usize>>,
}

/// A map from id to structure, in insertion order (Eris's `Collection`).
///
/// A `Collection` is a cheap handle: clones share the same items. Reads return `Arc` snapshots;
/// an update replaces an item with an updated copy, so a snapshot held elsewhere never changes
/// under its holder. Locks are taken only inside these methods and never held across an
/// `.await` or a callback: the callbacks of [`Collection::find`] and friends run on a snapshot
/// of the items, so they may use the collection themselves. The one exception is the closure of
/// [`Collection::modify`], which changes the item in place and so runs with the collection
/// locked: it must not use the same collection.
pub struct Collection<V: Cached> {
    inner: Arc<Shared<V>>,
}

impl<V: Cached> Clone for Collection<V> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<V: Cached> Default for Collection<V> {
    fn default() -> Self {
        Self::new(None)
    }
}

impl<V: Cached> fmt::Debug for Collection<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self} ({} items)", self.len())
    }
}

/// `[Collection<Name>]`, Eris's `toString`.
impl<V: Cached> fmt::Display for Collection<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[Collection<{}>]", V::NAME)
    }
}

impl<V: Cached> Collection<V> {
    /// A collection holding at most `limit` items (`None`: no limit; `Some(0)`: nothing is
    /// stored).
    pub fn new(limit: Option<usize>) -> Self {
        Self {
            inner: Arc::new(Shared {
                items: RwLock::new(Inner {
                    map: IndexMap::new(),
                    on_update: None,
                }),
                limit: Mutex::new(limit),
            }),
        }
    }

    fn read(&self) -> RwLockReadGuard<'_, Inner<V>> {
        self.inner.items.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self) -> RwLockWriteGuard<'_, Inner<V>> {
        self.inner.items.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// The size limit.
    pub fn limit(&self) -> Option<usize> {
        *self.inner.limit.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Changes the size limit (items beyond it are evicted at the next insertion).
    pub fn set_limit(&self, limit: Option<usize>) {
        *self.inner.limit.lock().unwrap_or_else(PoisonError::into_inner) = limit;
    }

    /// Number of items.
    pub fn len(&self) -> usize {
        self.read().map.len()
    }

    /// Whether the collection is empty.
    pub fn is_empty(&self) -> bool {
        self.read().map.is_empty()
    }

    /// The item with this id.
    pub fn get(&self, key: &V::Key) -> Option<Arc<V>> {
        self.read().map.get(key).cloned()
    }

    /// Whether an item has this id.
    pub fn has(&self, key: &V::Key) -> bool {
        self.read().map.contains_key(key)
    }

    /// Every item, in insertion order.
    pub fn values(&self) -> Vec<Arc<V>> {
        self.read().map.values().cloned().collect()
    }

    /// Every id, in insertion order.
    pub fn keys(&self) -> Vec<V::Key> {
        self.read().map.keys().copied().collect()
    }

    fn evict(inner: &mut Inner<V>, limit: Option<usize>) {
        if let Some(limit) = limit.filter(|l| *l > 0) {
            while inner.map.len() > limit {
                inner.map.shift_remove_index(0);
            }
        }
    }

    /// Stores an item (Eris's `add` with an instance): an existing item with the same id is
    /// kept and returned unless `replace` is true; a replaced item keeps its position. With a
    /// limit of 0 nothing is stored and the item is returned. The oldest items beyond the limit
    /// are evicted.
    pub fn add(&self, item: V, replace: bool) -> Arc<V> {
        let mut inner = self.write();
        if self.limit() == Some(0) {
            return Arc::new(item);
        }
        let key = item.key();
        if let Some(existing) = inner.map.get(&key)
            && !replace
        {
            return Arc::clone(existing);
        }
        let item = Arc::new(item);
        inner.map.insert(key, Arc::clone(&item));
        Self::evict(&mut inner, self.limit());
        item
    }

    /// Stores an item, replacing an existing one with the same id in place (`Map.set`, which
    /// Eris's `Collection` inherits: the limit does not apply and nothing is evicted).
    pub fn set(&self, item: V) -> Arc<V> {
        let item = Arc::new(item);
        self.write().map.insert(item.key(), Arc::clone(&item));
        item
    }

    /// Removes the item with this id and returns it (`None` when absent: Eris returns `null`).
    pub fn remove(&self, key: &V::Key) -> Option<Arc<V>> {
        self.write().map.shift_remove(key)
    }

    /// Removes every item.
    pub fn clear(&self) {
        self.write().map.clear();
    }

    /// Changes the item with this id in place (a copy replaces it when a snapshot is held
    /// elsewhere) and returns the updated item; `None` when absent. `f` runs with the collection
    /// locked, so the change cannot interleave with another one: it must not use this
    /// collection (doing so would deadlock).
    pub fn modify(&self, key: &V::Key, f: impl FnOnce(&mut V)) -> Option<Arc<V>> {
        let (updated, hook) = {
            let mut inner = self.write();
            let hook = inner.on_update.clone();
            let slot = inner.map.get_mut(key)?;
            f(Arc::make_mut(slot));
            (Arc::clone(slot), hook)
        };
        if let Some(hook) = hook {
            hook(&updated);
        }
        Some(updated)
    }

    /// Runs `hook` after every in-place change of an item ([`Collection::modify`] and the
    /// updates built on it), with the lock released. Eris's structures are shared objects, so a
    /// change shows wherever they are referenced; the client uses this to refresh the copies
    /// other structures keep.
    pub(crate) fn on_update(&self, hook: impl Fn(&Arc<V>) + Send + Sync + 'static) {
        self.write().on_update = Some(Arc::new(hook));
    }

    /// Whether every item satisfies the predicate (`true` when empty); stops at the first
    /// failure.
    pub fn every(&self, mut f: impl FnMut(&V) -> bool) -> bool {
        self.values().iter().all(|v| f(v))
    }

    /// Whether at least one item satisfies the predicate (`false` when empty).
    pub fn some(&self, mut f: impl FnMut(&V) -> bool) -> bool {
        self.values().iter().any(|v| f(v))
    }

    /// The items that satisfy the predicate, in insertion order (a `Vec`, not a collection).
    pub fn filter(&self, mut f: impl FnMut(&V) -> bool) -> Vec<Arc<V>> {
        self.values().into_iter().filter(|v| f(v)).collect()
    }

    /// The first item that satisfies the predicate.
    pub fn find(&self, mut f: impl FnMut(&V) -> bool) -> Option<Arc<V>> {
        self.values().into_iter().find(|v| f(v))
    }

    /// The callback results, in insertion order.
    pub fn map<R>(&self, mut f: impl FnMut(&V) -> R) -> Vec<R> {
        self.values().iter().map(|v| f(v)).collect()
    }

    /// A uniformly random item (`None` when empty).
    pub fn random(&self) -> Option<Arc<V>> {
        let values = self.values();
        if values.is_empty() {
            return None;
        }
        let index = fastrand::usize(..values.len());
        values.into_iter().nth(index)
    }

    /// Folds the items into an accumulator, starting with `init` (Eris's `reduce` with an
    /// initial value).
    pub fn fold<A>(&self, init: A, mut f: impl FnMut(A, &V) -> A) -> A {
        self.values().iter().fold(init, |acc, v| f(acc, v))
    }

    /// Folds the items without initial value: the first item is the accumulator and folding
    /// starts at the second (`None` when empty), as Eris's `reduce` without initial value.
    pub fn reduce(&self, f: impl FnMut(Arc<V>, Arc<V>) -> Arc<V>) -> Option<Arc<V>> {
        let mut iter = self.values().into_iter();
        let first = iter.next()?;
        Some(iter.fold(first, f))
    }
}

impl<V: FromPayload> Collection<V> {
    /// Adds a structure built from a raw payload (Eris's `add` with raw data). With a limit of 0
    /// the structure is built and returned without being stored.
    pub fn add_raw(&self, data: &Value, ctx: V::Ctx<'_>, replace: bool) -> Result<Arc<V>, Error> {
        if self.limit() == Some(0) {
            return Ok(Arc::new(V::build(data, ctx)?));
        }
        let key = V::key_of(data).ok_or_else(|| Error::Invalid("Missing object id".to_string()))?;
        if !replace && let Some(existing) = self.get(&key) {
            return Ok(existing);
        }
        // Built without the lock: an item another task stored meanwhile is kept unless replacing.
        Ok(self.add(V::build(data, ctx)?, replace))
    }

    /// Updates the item with the payload's id in place and returns it, or adds it when absent
    /// (Eris's `update`).
    pub fn update(&self, data: &Value, ctx: V::Ctx<'_>) -> Result<Arc<V>, Error> {
        let key = V::key_of(data).ok_or_else(|| Error::Invalid("Missing object id".to_string()))?;
        if let Some(updated) = self.modify(&key, |item| item.apply(data, ctx)) {
            return Ok(updated);
        }
        if self.limit() == Some(0) {
            return Ok(Arc::new(V::build(data, ctx)?));
        }
        // Built without the lock (building may use other collections). Another task may add the
        // same item meanwhile: that one is then updated with this payload instead of being kept
        // as is, so no payload is lost.
        let built = V::build(data, ctx)?;
        {
            let mut inner = self.write();
            if !inner.map.contains_key(&key) {
                let item = Arc::new(built);
                inner.map.insert(key, Arc::clone(&item));
                Self::evict(&mut inner, self.limit());
                return Ok(item);
            }
        }
        match self.modify(&key, |item| item.apply(data, ctx)) {
            Some(updated) => Ok(updated),
            // Removed again meanwhile: the structure is built without being stored.
            None => Ok(Arc::new(V::build(data, ctx)?)),
        }
    }
}

impl<V: Cached + ToJson> ToJson for Collection<V> {
    /// An object keyed by item id (not an array), as Eris's `toJSON`.
    fn to_json(&self) -> Value {
        let mut map = Map::new();
        for v in self.values() {
            map.insert(v.key().to_string(), v.to_json());
        }
        Value::Object(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Debug, Clone, PartialEq)]
    struct Item {
        id: u64,
        name: String,
    }

    impl Cached for Item {
        type Key = u64;
        const NAME: &'static str = "Item";
        fn key(&self) -> u64 {
            self.id
        }
    }

    impl FromPayload for Item {
        type Ctx<'a> = &'a str;
        fn key_of(data: &Value) -> Option<u64> {
            data.get("id").and_then(Value::as_u64)
        }
        fn build(data: &Value, ctx: &str) -> Result<Self, Error> {
            Ok(Item {
                id: data["id"].as_u64().unwrap_or(0),
                name: format!("{ctx}{}", data["name"].as_str().unwrap_or("")),
            })
        }
        fn apply(&mut self, data: &Value, ctx: &str) {
            if let Some(n) = data.get("name").and_then(Value::as_str) {
                self.name = format!("{ctx}{n}");
            }
        }
    }

    impl ToJson for Item {
        fn to_json(&self) -> Value {
            json!({ "id": self.id.to_string(), "name": self.name })
        }
    }

    fn item(id: u64, name: &str) -> Item {
        Item {
            id,
            name: name.to_string(),
        }
    }

    // parity: Collection.constructor:limit-optional
    #[test]
    fn limit_is_optional_and_zero_stores_nothing() {
        let unbounded: Collection<Item> = Collection::new(None);
        for i in 0..1000 {
            unbounded.add(item(i, ""), false);
        }
        assert_eq!(unbounded.len(), 1000);
        let none: Collection<Item> = Collection::new(Some(0));
        let built = none.add_raw(&json!({ "id": 1, "name": "a" }), "x-", false).unwrap();
        assert_eq!(built.name, "x-a");
        assert!(none.is_empty());
        assert_eq!(none.add(item(2, "b"), false).name, "b");
        assert!(none.is_empty());
    }

    // parity: Collection.add:limit-zero-no-store, Collection.add:null-id-throws
    #[test]
    fn add_raw_requires_an_id_except_with_limit_zero() {
        let c: Collection<Item> = Collection::new(None);
        let err = c.add_raw(&json!({ "name": "a" }), "", false).unwrap_err();
        assert_eq!(err.to_string(), "Missing object id");
        assert!(c.add_raw(&json!({ "id": 0, "name": "zero" }), "", false).is_ok());
        assert!(c.has(&0));
        let zero: Collection<Item> = Collection::new(Some(0));
        assert!(zero.add_raw(&json!({ "name": "no id" }), "", false).is_ok());
    }

    // parity: Collection.add:existing-kept, Collection.add:construct-from-raw
    #[test]
    fn add_keeps_existing_items_unless_replace() {
        let c: Collection<Item> = Collection::new(None);
        let first = c.add_raw(&json!({ "id": 1, "name": "a" }), "raw-", false).unwrap();
        assert_eq!(first.name, "raw-a");
        let again = c.add(item(1, "b"), false);
        assert_eq!(again.name, "raw-a");
        assert!(Arc::ptr_eq(&first, &again));
        let replaced = c.add(item(1, "c"), true);
        assert_eq!(replaced.name, "c");
        assert_eq!(c.get(&1).unwrap().name, "c");
        let stored = c.add(item(2, "instance"), false);
        assert_eq!(stored.name, "instance");
    }

    // parity: Collection.add:evict-oldest, Collection.add:replace-keeps-position
    #[test]
    fn eviction_follows_insertion_order() {
        let c: Collection<Item> = Collection::new(Some(3));
        for i in 1..=3 {
            c.add(item(i, ""), false);
        }
        c.add(item(1, "replaced"), true);
        c.add(item(4, ""), false);
        assert_eq!(c.keys(), vec![2, 3, 4]);
        c.set_limit(Some(1));
        c.add(item(5, ""), false);
        assert_eq!(c.keys(), vec![5]);
    }

    // parity: Collection.update:missing-id-throws, Collection.update:update-existing, Collection.update:add-when-absent
    #[test]
    fn update_changes_in_place_or_adds() {
        let c: Collection<Item> = Collection::new(None);
        assert_eq!(
            c.update(&json!({ "name": "x" }), "").unwrap_err().to_string(),
            "Missing object id"
        );
        let added = c.update(&json!({ "id": 7, "name": "a" }), "new-").unwrap();
        assert_eq!(added.name, "new-a");
        let held = c.get(&7).unwrap();
        let updated = c.update(&json!({ "id": 7, "name": "b" }), "upd-").unwrap();
        assert_eq!(updated.name, "upd-b");
        assert_eq!(c.get(&7).unwrap().name, "upd-b");
        // A snapshot taken before the update keeps its values.
        assert_eq!(held.name, "new-a");
        assert_eq!(c.len(), 1);
    }

    // parity: Collection.every:empty-true, Collection.every:short-circuit, Collection.some:empty-false
    #[test]
    fn every_and_some() {
        let c: Collection<Item> = Collection::new(None);
        assert!(c.every(|_| false));
        assert!(!c.some(|_| true));
        for i in 1..=4 {
            c.add(item(i, ""), false);
        }
        let mut calls = 0;
        assert!(!c.every(|i| {
            calls += 1;
            i.id < 2
        }));
        assert_eq!(calls, 2);
        assert!(c.some(|i| i.id == 3));
        assert!(!c.some(|i| i.id == 9));
    }

    // parity: Collection.filter:returns-array, Collection.map:returns-array, Collection.find:none-undefined
    #[test]
    fn filter_map_and_find() {
        let c: Collection<Item> = Collection::new(None);
        for i in [3, 1, 2] {
            c.add(item(i, ""), false);
        }
        let odd: Vec<u64> = c.filter(|i| i.id % 2 == 1).iter().map(|i| i.id).collect();
        assert_eq!(odd, vec![3, 1]);
        assert_eq!(c.map(|i| i.id * 10), vec![30, 10, 20]);
        assert_eq!(c.find(|i| i.id < 3).unwrap().id, 1);
        assert!(c.find(|i| i.id > 3).is_none());
    }

    // parity: Collection.random:empty-undefined, Collection.random:uniform
    #[test]
    fn random_reaches_every_item() {
        let c: Collection<Item> = Collection::new(None);
        assert!(c.random().is_none());
        for i in 0..4 {
            c.add(item(i, ""), false);
        }
        let mut seen = [false; 4];
        for _ in 0..2000 {
            seen[c.random().unwrap().id as usize] = true;
        }
        assert_eq!(seen, [true; 4]);
    }

    // parity: Collection.reduce:no-initial-uses-first, Collection.reduce:empty-no-initial
    #[test]
    fn reduce_and_fold() {
        let c: Collection<Item> = Collection::new(None);
        assert!(c.reduce(|a, _| a).is_none());
        assert_eq!(c.fold(5, |acc, i| acc + i.id), 5);
        for i in 1..=3 {
            c.add(item(i, &i.to_string()), false);
        }
        let mut seen = Vec::new();
        let r = c.reduce(|acc, v| {
            seen.push((acc.id, v.id));
            if v.id > acc.id { v } else { acc }
        });
        assert_eq!(r.unwrap().id, 3);
        assert_eq!(seen, vec![(1, 2), (2, 3)]);
        assert_eq!(c.fold(0, |acc, i| acc + i.id), 6);
    }

    // parity: Collection.remove:absent-null, Collection.remove:returns-removed
    #[test]
    fn remove_returns_the_item() {
        let c: Collection<Item> = Collection::new(None);
        assert!(c.remove(&1).is_none());
        c.add(item(1, "a"), false);
        assert_eq!(c.remove(&1).unwrap().name, "a");
        assert!(c.is_empty());
    }

    // parity: Collection.toString:format, Collection.toJSON:object-by-id
    #[test]
    fn string_and_json_forms() {
        let c: Collection<Item> = Collection::new(None);
        c.add(item(1, "a"), false);
        c.add(item(2, "b"), false);
        assert_eq!(c.to_string(), "[Collection<Item>]");
        assert_eq!(
            c.to_json(),
            json!({ "1": { "id": "1", "name": "a" }, "2": { "id": "2", "name": "b" } })
        );
    }

    #[test]
    fn callbacks_may_use_the_collection() {
        let c: Collection<Item> = Collection::new(None);
        c.add(item(1, ""), false);
        let other = c.clone();
        assert!(c.some(|_| other.len() == 1 && other.get(&1).is_some()));
        c.find(|_| {
            other.add(item(2, ""), false);
            false
        });
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn set_is_map_set() {
        // Map.set ignores Eris's limit: it stores and evicts nothing.
        let none: Collection<Item> = Collection::new(Some(0));
        none.set(item(1, "a"));
        assert!(none.has(&1));
        let one: Collection<Item> = Collection::new(Some(1));
        one.add(item(1, "a"), false);
        one.set(item(2, "b"));
        assert_eq!(one.keys(), vec![1, 2]);
        one.set(item(1, "c"));
        assert_eq!(
            (one.keys(), one.get(&1).unwrap().name.clone()),
            (vec![1, 2], "c".to_string())
        );
    }

    #[test]
    fn the_update_hook_runs_after_in_place_changes_unlocked() {
        let c: Collection<Item> = Collection::new(None);
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (log, other) = (Arc::clone(&seen), c.clone());
        c.on_update(move |item| {
            // The lock is released: the hook may read the collection.
            assert!(other.has(&item.id));
            log.lock().unwrap().push(item.name.clone());
        });
        c.add(item(1, "a"), false);
        assert!(seen.lock().unwrap().is_empty(), "adding is no in-place change");
        c.modify(&1, |i| i.name = "b".into());
        c.update(&json!({ "id": 1, "name": "c" }), "").unwrap();
        assert_eq!(*seen.lock().unwrap(), vec!["b".to_string(), "c".to_string()]);
    }
}
