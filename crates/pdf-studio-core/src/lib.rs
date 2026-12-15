pub mod archive_import;
pub mod book_pagination;
pub mod email_validation;
pub mod latex_repair;
pub mod latex_rule_repair;
pub mod question_detector;
pub mod types;
pub mod whiteboard;
pub mod whiteboard_codec;
pub mod workspace;

#[cfg(test)]
mod extra_tests {
    use super::book_pagination::{
        detect_chapter_opener_line, is_toc_header_line, parse_toc_entry_line,
        resolve_chapters_from_toc_hits,
    };
    use super::workspace::{
        describe_auth_error, merge_workspaces, normalize_supabase_url, resolve_main_file_id,
        sanitize_file_name, unique_name, LatexFileNode, LatexProjectNode, LatexRootNode,
        LatexWorkspaceState,
    };
    use std::collections::HashMap;

    #[test]
    fn workspace_merge_respects_tombstones_and_lww() {
        assert_eq!(sanitize_file_name("main"), "main.tex");
        assert_eq!(sanitize_file_name("sections/ch1"), "sections/ch1.tex");
        assert_eq!(sanitize_file_name("../refs.bib"), "refs.bib");
        assert_eq!(sanitize_file_name("styles\\macros.sty"), "styles/macros.sty");
        assert_eq!(unique_name(&["notes.tex"], "notes.tex"), "notes-2.tex");
        assert_eq!(
            normalize_supabase_url("https://xyz.supabase.co/rest/v1/"),
            "https://xyz.supabase.co"
        );
        assert!(describe_auth_error("Invalid login credentials").contains("Sign Up"));

        let local = LatexWorkspaceState {
            tree: vec![LatexRootNode::Project(LatexProjectNode {
                id: "p1".into(),
                name: "Thesis".into(),
                main_file_id: Some("f_keep".into()),
                created_at: 10,
                updated_at: 50,
                files: vec![
                    LatexFileNode {
                        id: "f_keep".into(),
                        name: "main.tex".into(),
                        content: "local_v2".into(),
                        updated_at: 50,
                    },
                    LatexFileNode {
                        id: "f_deleted".into(),
                        name: "old.tex".into(),
                        content: "stale".into(),
                        updated_at: 20,
                    },
                ],
            })],
            active_file_id: Some("f_keep".into()),
        };

        let cloud = LatexWorkspaceState {
            tree: vec![LatexRootNode::Project(LatexProjectNode {
                id: "p1".into(),
                name: "Thesis".into(),
                main_file_id: None,
                created_at: 10,
                updated_at: 30,
                files: vec![LatexFileNode {
                    id: "f_keep".into(),
                    name: "main.tex".into(),
                    content: "cloud_v1".into(),
                    updated_at: 30,
                }],
            })],
            active_file_id: None,
        };

        let mut tombstones = HashMap::new();
        tombstones.insert("f_deleted".to_string(), 40u64);
        let merged = merge_workspaces(&local, &cloud, &tombstones);
        match &merged.tree[0] {
            LatexRootNode::Project(p) => {
                assert_eq!(p.files.len(), 1);
                assert_eq!(p.files[0].content, "local_v2");
                assert_eq!(resolve_main_file_id(p).as_deref(), Some("f_keep"));
            }
            _ => panic!("expected project"),
        }
    }

    #[test]
    fn book_pagination_parses_toc_and_applies_median_offset() {
        assert!(is_toc_header_line("  TABLE OF CONTENTS  "));
        assert!(detect_chapter_opener_line("CHAPTER 3: Vector Calculus").is_some());
        let h1 = parse_toc_entry_line("Chapter 1: Linear Algebra ........... 1").expect("h1");
        let h2 = parse_toc_entry_line("Chapter 2: Differential Equations ... 25").expect("h2");
        let mapped = resolve_chapters_from_toc_hits(
            "Engineering Mathematics",
            &[h1, h2],
            &[(1, 13), (25, 37)],
            120,
        );
        assert_eq!(mapped.chapters.len(), 2);
        assert_eq!(mapped.chapters[0].start_page, Some(13));
        assert_eq!(mapped.chapters[0].end_page, Some(36));
        assert_eq!(mapped.chapters[1].start_page, Some(37));
        assert_eq!(mapped.chapters[1].end_page, Some(120));
    }
}
