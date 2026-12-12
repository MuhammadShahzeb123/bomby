//! Native toolbar actions use a snapshot of the approved extension. Only
//! bounded PNG pixels are retained. The toolbar never loads extension URLs.
use super::*;
use gtk::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use png::ColorType;
use std::{collections::HashMap, io::Cursor};

#[derive(Serialize, Deserialize)]
pub(super) struct Icon {
    side: u32,
    rgba: String,
}

fn path(config: &Value) -> Option<&str> {
    if let Some(value) = config.as_str() {
        return Some(value);
    }
    config
        .as_object()?
        .iter()
        .filter_map(|(size, path)| Some((size.parse::<u32>().ok()?, path.as_str()?)))
        .min_by_key(|(size, _)| size.abs_diff(32))
        .map(|(_, file)| file)
}

impl Icon {
    pub fn read(dir: &Path, m: &Value) -> Option<Self> {
        let file = path(&m["action"]["default_icon"])
            .or_else(|| path(&m["browser_action"]["default_icon"]))
            .or_else(|| path(&m["icons"]))?;
        let source = files::bytes(dir, file, 128 * 1024).ok()?;
        let mut decoder =
            png::Decoder::new_with_limits(Cursor::new(source), png::Limits { bytes: 1024 * 1024 });
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().ok()?;
        let side = reader.info().width;
        if !(1..=128).contains(&side)
            || reader.info().height != side
            || reader.info().animation_control.is_some()
        {
            return None;
        }
        let mut frame = vec![0; reader.output_buffer_size()?];
        let info = reader.next_frame(&mut frame).ok()?;
        let mut pixels = Vec::with_capacity((side * side * 4) as usize);
        for pixel in frame[..info.buffer_size()].chunks_exact(info.color_type.samples()) {
            let rgba = match info.color_type {
                ColorType::Rgb => [pixel[0], pixel[1], pixel[2], 255],
                ColorType::Rgba => [pixel[0], pixel[1], pixel[2], pixel[3]],
                ColorType::Grayscale => [pixel[0], pixel[0], pixel[0], 255],
                ColorType::GrayscaleAlpha => [pixel[0], pixel[0], pixel[0], pixel[1]],
                ColorType::Indexed => return None,
            };
            pixels.extend_from_slice(&rgba);
        }
        Some(Self {
            side,
            rgba: glib::base64_encode(&pixels).into(),
        })
    }

    fn image(&self) -> Option<Pixbuf> {
        if !(1..=128).contains(&self.side) || self.rgba.len() > 90_000 || self.rgba.contains('\0') {
            return None;
        }
        let bytes = glib::base64_decode(&self.rgba);
        let side = self.side as i32;
        if bytes.len() != (side * side * 4) as usize {
            return None;
        }
        Pixbuf::from_bytes(
            &glib::Bytes::from_owned(bytes),
            Colorspace::Rgb,
            true,
            8,
            side,
            side,
            side * 4,
        )
        .scale_simple(18, 18, InterpType::Bilinear)
    }
}

pub struct Action {
    pub name: String,
    pub pinned: bool,
    pub image: Option<Pixbuf>,
}

impl Action {
    pub fn list(profile: &Profile, toolbar: bool) -> Result<Vec<Self>> {
        if profile.private() {
            return Ok(vec![]);
        }
        // Avoid parsing every extension body at startup. The pin table is the
        // small outer loop and the name lookups use the extensions index.
        let query = if toolbar {
            "SELECT e.name, json_extract(e.contents,'$.icon'), 1
             FROM extension_pins p CROSS JOIN extensions e ON e.name=p.name
             WHERE e.enabled=1 AND json_type(e.contents,'$.popup')='object'
             ORDER BY p.rowid LIMIT 8"
        } else {
            "SELECT e.name, json_extract(e.contents,'$.icon'), p.name IS NOT NULL
             FROM extensions e LEFT JOIN extension_pins p ON e.name=p.name
             WHERE e.enabled=1 AND json_type(e.contents,'$.popup')='object'
             ORDER BY e.name COLLATE NOCASE"
        };
        let mut stmt = profile.db.0.prepare(query)?;
        let rows = stmt.query_map([], |row| {
            let icon = row
                .get::<_, Option<String>>(1)?
                .and_then(|v| serde_json::from_str::<Icon>(&v).ok());
            Ok(Self {
                name: row.get(0)?,
                pinned: row.get(2)?,
                image: icon.and_then(|i| i.image()),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn pin(db: &Store, name: &str, on: bool) -> Result<()> {
        if on {
            db.0.execute(
                "INSERT OR IGNORE INTO extension_pins
                SELECT name FROM extensions WHERE name=? AND enabled=1
                AND json_type(contents,'$.popup')='object'",
                [name],
            )?;
        } else {
            db.0.execute("DELETE FROM extension_pins WHERE name=?", [name])?;
        }
        Ok(())
    }
}

/// Map only exact Chrome IDs belonging to extensions the importer recognized.
/// A saved position never enables an extension or authorizes a permission.
pub fn import_pins(db: &Store, prefs: &Value) -> Result<usize> {
    let Some(list) = prefs["extensions"]["pinned_extensions"].as_array() else {
        return Ok(0);
    };
    let mut read = db.0.prepare(
        "SELECT json_extract(contents,'$.metadata.id') AS id, name FROM extensions
         WHERE json_type(contents,'$.popup')='object' AND json_type(contents,'$.metadata.id')='text'
         GROUP BY id HAVING count(*)=1",
    )?;
    let eligible = read
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<HashMap<String, String>>>()?;
    let mut insert =
        db.0.prepare("INSERT OR IGNORE INTO extension_pins VALUES (?)")?;
    let mut count = 0;
    for id in list
        .iter()
        .filter_map(Value::as_str)
        .filter(|s| metadata::valid_id(s))
        .take(256)
    {
        if let Some(name) = eligible.get(id) {
            count += insert.execute([name])?;
        }
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    #[test]
    fn png_action_is_bounded_and_never_uses_an_external_path() {
        let dir = files::fixture("ext-icon");
        let mut bytes = vec![];
        {
            let mut png = png::Encoder::new(&mut bytes, 2, 2);
            png.set_color(ColorType::Rgba);
            png.write_header()
                .unwrap()
                .write_image_data(&[76; 16])
                .unwrap();
        }
        fs::write(dir.join("icon.png"), &bytes).unwrap();
        let m = json!({"action":{"default_icon":{"16":"notfound.png","32":"icon.png"}}});
        let icon = Icon::read(&dir, &m).unwrap();
        assert_eq!(icon.image().unwrap().width(), 18);
        let untrusted = json!({"action":{"default_icon":"../icon.png"}});
        assert!(Icon::read(&dir, &untrusted).is_none());
        fs::write(dir.join("icon.png"), vec![1; 129 * 1024]).unwrap();
        assert!(Icon::read(&dir, &m).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn toolbar_order_never_enables_or_resurrects_actions() {
        let db = Store::open(None).unwrap();
        let id = "b".repeat(32);
        let data = json!({"popup":{},"metadata":{"id":id}});
        db.0.execute(
            "INSERT INTO extensions VALUES ('B',?,0)",
            [data.to_string()],
        )
        .unwrap();
        let prefs = json!({"extensions":{"pinned_extensions":["x","c".repeat(32),id,id]}});
        assert_eq!(import_pins(&db, &prefs).unwrap(), 1);
        assert_eq!(
            db.0.query_row("SELECT enabled FROM extensions", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        db.0.execute("DELETE FROM extensions", []).unwrap();
        Action::pin(&db, "B", true).unwrap();
        assert_eq!(
            db.0.query_row("SELECT count(*) FROM extension_pins", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
