//! Values that come in while the agent is still at work: they go to the places
//! that wait for them, and everything else stays as it stands.
use super::known::Place;
use super::written::{spoken, Pages};
use super::*;

impl Section {
    /// This with the values of `new` where it has none that a page gives, or
    /// nothing if there is none to take.
    pub(in crate::workspace) fn filled(&self, new: &Self, pages: &Pages) -> Option<Self> {
        let (
            Self::Grid {
                columns,
                rows,
                heads,
                pick,
                told,
                named,
                measures,
            },
            Self::Grid {
                columns: labels,
                rows: lines,
                told: told_now,
                ..
            },
        ) = (self, new)
        else {
            return None;
        };
        if told.is_some() != told_now.is_some() {
            return None;
        }
        let places = pages.places(rows, heads);
        let mut out = rows.clone();
        let mut took = false;
        for ((row, places), out) in rows.iter().zip(places).zip(&mut out) {
            let name = spoken(row.cells.first()?);
            for (i, place) in (1..).zip(places) {
                if matches!(place, Place::Known(_)) {
                    continue;
                }
                let value = columns
                    .get(i)
                    .and_then(|what| hands::place_in(labels, lines, &name, what))
                    .and_then(|(r, c)| lines[r].cells.get(c))
                    .filter(|value| !value.is_empty() && Some(*value) != out.cells.get(i));
                if let Some(value) = value {
                    out.cells[i].clone_from(value);
                    took = true;
                }
            }
        }
        took.then(|| Self::Grid {
            columns: columns.clone(),
            rows: out,
            heads: heads.clone(),
            pick: *pick,
            told: told.clone(),
            named: *named,
            measures: measures.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::known::Lacking;
    use super::super::layout::{Layout, Stands};
    use super::super::written::{read, settled, tests::page};
    use super::*;

    fn sources() -> [Source; 2] {
        [
            page("https://a.example/c10", "The C10 is 7.2 cm high.", true),
            page(
                "https://b.example/r10",
                "It is 8 cm high and takes €799.",
                true,
            ),
        ]
    }

    fn places(answer: &Answer, written: bool) -> Vec<Vec<Place>> {
        match Layout::so_far(answer.blocks(), &sources(), "", written).stands {
            Stands::Choice { things, .. } => {
                let of = |t: Thing| t.places.into_iter().map(|p| p.1).collect();
                things.into_iter().map(of).collect()
            }
            _ => vec![],
        }
    }

    #[test]
    fn a_table_stands_with_its_things_before_it_is_filled() {
        let sources = sources();
        let head =
            "# Take the C10\n\nIt is flat.\n\n| C10; R10 | Height | Price |\n|---|---|---|\n";
        let first = format!("{head}| **C10** [1] | 7.2 cm [1] | |\n| R10 [2");
        let (end, _) = settled(&first);
        assert!(first[..end].ends_with("| |\n"));
        let mut answer = Answer::default();
        let on = Pages::new(&sources, "").writes();
        // No word of it is there yet.
        answer.write(read(head, &on)).unwrap();
        assert!(places(&answer, false).is_empty());
        answer.write(read(&first[..end], &on)).unwrap();
        let so_far = places(&answer, false);
        assert!(matches!(
            so_far[0][..],
            [Place::Known(_), Place::Due(Lacking::Written)]
        ));
        assert_eq!(so_far[1], vec![Place::Due(Lacking::Written); 2]);
        // All of it is written, and two values are still to be found.
        let all =
            format!("{head}| **C10** [1] | 7.2 cm [1] | |\n| R10 [2] | flat enough | €799 [2] |\n");
        let whole = Pages::new(&sources, "").sought();
        answer.write(read(&all, &whole)).unwrap();
        let so_far = places(&answer, true);
        assert_eq!(so_far[0][1], Place::Due(Lacking::Sought));
        assert!(matches!(so_far[1][0], Place::Due(Lacking::Checked(_))));
        // The one that comes takes its place, and no other moves.
        let again =
            "| C10; R10 | Height |\n|---|---|\n| C10 [1] | 7 cm |\n| R10 [2] | 8 cm [2] |\n";
        let new = read(again, &on);
        let (Part::Written { section: new }, Part::Written { section: old }) =
            (&new[0], &answer.blocks()[2].part)
        else {
            panic!("tables")
        };
        let filled = old.filled(new, &whole).expect("a value");
        let Section::Grid { rows, columns, .. } = &filled else {
            panic!("a table")
        };
        assert_eq!(columns.len(), 3);
        assert_eq!(spoken(&rows[0].cells[1]), "7.2 cm");
        assert_eq!(spoken(&rows[1].cells[1]), "8 cm");
        assert!(filled.filled(new, &whole).is_none());
    }

    #[test]
    fn what_is_told_of_things_comes_in_line_by_line() {
        let sources = sources();
        let words = "```each C10; R10\n**C10** [1]\nfor: it is flat\nagai";
        let (end, inside) = settled(words);
        assert!(inside && words[..end].ends_with("flat\n"));
        let mut answer = Answer::default();
        let on = Pages::new(&sources, "").writes();
        answer.write(read(&words[..end], &on)).unwrap();
        let so_far = places(&answer, false);
        assert!(matches!(
            so_far[0][..],
            [Place::Said(_), Place::Due(Lacking::Written)]
        ));
        assert_eq!(so_far[1], vec![Place::Due(Lacking::Written); 2]);
        // One that was not named first stands once it is whole.
        let (end, _) = settled("```each\n**C10** [1]\nfor: it is flat\n");
        assert_eq!(end, 0);
    }
}
