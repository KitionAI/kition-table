//! Integer ids of one kind of object, local to an [`super::Index`].
//!
//! The API names tables, fields, views, records and links by `i64` ids. They are given out when
//! the document is opened, in document order (see [`super::Index::build`]), and never reused: an
//! object that is deleted keeps its id, so it gets the same one back when an undo restores it.

use std::collections::HashMap;

use kition_kdm::ObjectId;

/// The ids of one kind of object: object id to integer id and back. Ids start at 1.
#[derive(Debug, Clone, Default)]
pub struct IdMap {
    by_object: HashMap<ObjectId, i64>,
    /// The object of id `n` at `n - 1`.
    objects: Vec<ObjectId>,
}

impl IdMap {
    /// The object's id, given out now when it has none yet.
    pub fn assign(&mut self, object: &ObjectId) -> i64 {
        if let Some(id) = self.by_object.get(object) {
            return *id;
        }
        self.objects.push(object.clone());
        let id = i64::try_from(self.objects.len()).unwrap_or(i64::MAX);
        self.by_object.insert(object.clone(), id);
        id
    }

    /// The object's id, if it has one (live or deleted).
    pub fn id(&self, object: &ObjectId) -> Option<i64> {
        self.by_object.get(object).copied()
    }

    /// The object an id was given to.
    pub fn object(&self, id: i64) -> Option<&ObjectId> {
        usize::try_from(id).ok().and_then(|id| id.checked_sub(1)).and_then(|at| self.objects.get(at))
    }

    /// How many ids were given out.
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::IdMap;
    use kition_kdm::ObjectId;

    #[test]
    fn ids_start_at_one_and_stay() {
        let mut ids = IdMap::default();
        let a = ObjectId::from_string("a".to_owned());
        let b = ObjectId::from_string("b".to_owned());
        assert_eq!(ids.assign(&a), 1);
        assert_eq!(ids.assign(&b), 2);
        assert_eq!(ids.assign(&a), 1);
        assert_eq!(ids.id(&b), Some(2));
        assert_eq!(ids.object(2), Some(&b));
        assert_eq!(ids.object(0), None);
        assert_eq!(ids.object(3), None);
        assert_eq!(ids.len(), 2);
    }
}
