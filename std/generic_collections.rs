//! Rust-backend counterparts of the statically specialized native APIs.
//! Rust's real collections implement the same logical operations; no native
//! executor ever calls these functions. Constructor fill values are ignored
//! because Rust does not need occupied placeholder lanes.
pub use std::collections::{HashMap, HashSet, VecDeque};

macro_rules! map_api {
    ($key:ty, $new:ident, $len:ident, $contains:ident, $get:ident, $insert:ident, $remove:ident) => {
        pub fn $new<V>(_fill: V) -> HashMap<$key, V> {
            HashMap::new()
        }
        pub fn $len<V>(table: &HashMap<$key, V>) -> i64 {
            table.len() as i64
        }
        pub fn $contains<V>(table: &HashMap<$key, V>, key: $key) -> bool {
            table.contains_key(&key)
        }
        pub fn $get<V: Copy>(table: &HashMap<$key, V>, key: $key) -> Result<V, i64> {
            table.get(&key).copied().ok_or(1)
        }
        pub fn $insert<V>(mut table: HashMap<$key, V>, key: $key, value: V) -> HashMap<$key, V> {
            table.insert(key, value);
            table
        }
        pub fn $remove<V>(table: &mut HashMap<$key, V>, key: $key) {
            table.remove(&key);
        }
    };
}
map_api!(
    i64,
    hashmap_int_new,
    hashmap_int_len,
    hashmap_int_contains,
    hashmap_int_get,
    hashmap_int_insert,
    hashmap_int_remove
);
map_api!(
    bool,
    hashmap_bool_new,
    hashmap_bool_len,
    hashmap_bool_contains,
    hashmap_bool_get,
    hashmap_bool_insert,
    hashmap_bool_remove
);

macro_rules! set_api {
    ($key:ty, $new:ident, $len:ident, $contains:ident, $insert:ident, $remove:ident) => {
        pub fn $new() -> HashSet<$key> {
            HashSet::new()
        }
        pub fn $len(table: &HashSet<$key>) -> i64 {
            table.len() as i64
        }
        pub fn $contains(table: &HashSet<$key>, key: $key) -> bool {
            table.contains(&key)
        }
        pub fn $insert(mut table: HashSet<$key>, key: $key) -> HashSet<$key> {
            table.insert(key);
            table
        }
        pub fn $remove(table: &mut HashSet<$key>, key: $key) {
            table.remove(&key);
        }
    };
}
set_api!(
    i64,
    hashset_int_new,
    hashset_int_len,
    hashset_int_contains,
    hashset_int_insert,
    hashset_int_remove
);
set_api!(
    bool,
    hashset_bool_new,
    hashset_bool_len,
    hashset_bool_contains,
    hashset_bool_insert,
    hashset_bool_remove
);

pub fn deque_new<T>(_fill: T) -> VecDeque<T> {
    VecDeque::new()
}
pub fn deque_len<T>(queue: &VecDeque<T>) -> i64 {
    queue.len() as i64
}
pub fn deque_get<T: Copy>(queue: &VecDeque<T>, index: i64) -> Result<T, i64> {
    let index = usize::try_from(index).map_err(|_| 1_i64)?;
    queue.get(index).copied().ok_or(1)
}
pub fn deque_front<T: Copy>(queue: &VecDeque<T>) -> Result<T, i64> {
    queue.front().copied().ok_or(1)
}
pub fn deque_back<T: Copy>(queue: &VecDeque<T>) -> Result<T, i64> {
    queue.back().copied().ok_or(1)
}
pub fn deque_push_back<T>(mut queue: VecDeque<T>, value: T) -> VecDeque<T> {
    queue.push_back(value);
    queue
}
pub fn deque_push_front<T>(mut queue: VecDeque<T>, value: T) -> VecDeque<T> {
    queue.push_front(value);
    queue
}
pub fn deque_pop_back<T>(queue: &mut VecDeque<T>) {
    queue.pop_back();
}
pub fn deque_pop_front<T>(queue: &mut VecDeque<T>) {
    queue.pop_front();
}

pub struct ScalarIterator<T> {
    values: Vec<T>,
    index: usize,
}
pub fn iterator_new<T: Copy>(values: &[T], _fill: T) -> ScalarIterator<T> {
    ScalarIterator {
        values: values.to_vec(),
        index: 0,
    }
}
pub fn iterator_has_next<T>(cursor: &ScalarIterator<T>) -> bool {
    cursor.index < cursor.values.len()
}
pub fn iterator_remaining<T>(cursor: &ScalarIterator<T>) -> i64 {
    (cursor.values.len() - cursor.index) as i64
}
pub fn iterator_current<T: Copy>(cursor: &ScalarIterator<T>) -> Result<T, i64> {
    cursor.values.get(cursor.index).copied().ok_or(1)
}
pub fn iterator_advance<T>(cursor: &mut ScalarIterator<T>) {
    if iterator_has_next(cursor) {
        cursor.index += 1;
    }
}
pub fn iterator_count_equal<T: PartialEq>(values: &[T], needle: T) -> i64 {
    values.iter().filter(|x| **x == needle).count() as i64
}
pub fn iterator_position<T: PartialEq>(values: &[T], needle: T) -> Result<i64, i64> {
    values
        .iter()
        .position(|x| *x == needle)
        .map(|i| i as i64)
        .ok_or(1)
}
pub fn iterator_collect_equal<T: Copy + PartialEq>(values: &[T], needle: T) -> Vec<T> {
    values.iter().copied().filter(|x| *x == needle).collect()
}

pub fn iterator_collect_not_equal<T: Copy + PartialEq>(values: &[T], needle: T) -> Vec<T> {
    values.iter().copied().filter(|v| *v != needle).collect()
}
pub fn iterator_reset<T>(cursor: &mut ScalarIterator<T>) {
    cursor.index = 0;
}
pub fn iterator_skip<T>(cursor: &mut ScalarIterator<T>, count: i64) {
    if let Ok(count) = usize::try_from(count) {
        cursor.index = cursor.index.saturating_add(count).min(cursor.values.len());
    }
}
pub fn deque_is_empty<T>(queue: &VecDeque<T>) -> bool {
    queue.is_empty()
}
pub fn deque_clear<T>(queue: &mut VecDeque<T>) {
    queue.clear();
}
