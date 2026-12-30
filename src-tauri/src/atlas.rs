use crate::annotations::Catalogue;
use anyhow::Result;
use serde::Serialize;

// Only send the classification once. Private photo associations are joined by
// Avibase ID in the viewer, so editing a photo never reloads the public tree.
#[derive(Serialize)]
pub struct Classification {
    pub release: String,
    pub taxa: Vec<Taxon>,
}

#[derive(Serialize)]
pub struct Taxon {
    pub seq: i64,
    pub parent: Option<i64>,
    pub rank: String,
    pub id: Option<String>,
    pub scientific: String,
    pub zh: Option<String>,
    pub english: Option<String>,
    pub extinction: Option<String>,
    pub china: bool,
}

impl Catalogue {
    pub fn classification(&self) -> Result<Classification> {
        let db = self.open()?;
        let release = db.query_row("SELECT value FROM metadata WHERE key='release'", [], |r| {
            r.get(0)
        })?;
        let mut stmt = db.prepare(
            "SELECT seq,parent_seq,rank,avibase_id,scientific,zh,english,extinction,
                EXISTS(SELECT 1 FROM distributions d WHERE d.avibase_id=t.avibase_id AND region='CN')
             FROM taxa t ORDER BY seq")?;
        let taxa = stmt
            .query_map([], |r| {
                Ok(Taxon {
                    seq: r.get(0)?,
                    parent: r.get(1)?,
                    rank: r.get(2)?,
                    id: r.get(3)?,
                    scientific: r.get(4)?,
                    zh: r.get(5)?,
                    english: r.get(6)?,
                    extinction: r.get(7)?,
                    china: r.get(8)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Classification { release, taxa })
    }
}
