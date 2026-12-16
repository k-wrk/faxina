mod common;

use common::*;
use faxina::model::GitState;
use faxina::scanner;
use std::fs;
use std::thread;
use std::time::Duration;

#[test]
fn discovers_projects_and_computes_sizes() {
    let temp = TempDir::new("scan");
    let root = temp.path.join("root");

    fs::create_dir_all(root.join("nested/beta")).unwrap();
    fs::write(root.join("nested/beta/package.json"), "{}").unwrap();
    fs::write(root.join("nested/beta/big.bin"), vec![0u8; 5000]).unwrap();

    fs::create_dir_all(root.join("alpha")).unwrap();
    fs::write(root.join("alpha/Cargo.toml"), "x").unwrap();
    fs::write(root.join("alpha/main.rs"), vec![0u8; 1000]).unwrap();

    fs::create_dir_all(root.join("node_modules/foo")).unwrap();
    fs::write(root.join("node_modules/foo/package.json"), "{}").unwrap();

    fs::create_dir_all(root.join(".hidden/proj")).unwrap();
    fs::write(root.join(".hidden/proj/Cargo.toml"), "x").unwrap();

    fs::create_dir_all(root.join("plain")).unwrap();
    fs::write(root.join("plain/file.txt"), "x").unwrap();

    let repo = root.join("myrepo");
    fs::create_dir_all(repo.join("sub")).unwrap();
    init_repo(&repo);
    commit_file(&repo, "a.txt", "abc", "init");
    fs::write(repo.join("sub/package.json"), "{}").unwrap();
    git(&repo, &["add", "sub/package.json"]);
    git(&repo, &["commit", "-m", "sub marker"]);

    let result = scanner::scan(std::slice::from_ref(&root), 4);
    let names: Vec<&str> = result.projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names.len(), 3);
    for expected in ["nested/beta", "alpha", "myrepo"] {
        assert!(names.contains(&expected), "faltou {expected}: {names:?}");
    }
    assert!(!names.iter().any(|n| n.contains("node_modules")));
    assert!(!names.iter().any(|n| n.contains(".hidden")));
    assert!(!names.iter().any(|n| n.contains("sub")));
    assert!(!names.contains(&"plain"));
    for pair in result.projects.windows(2) {
        assert!(pair[0].size_bytes >= pair[1].size_bytes);
    }

    let beta = result
        .projects
        .iter()
        .find(|p| p.name == "nested/beta")
        .unwrap();
    assert_eq!(beta.size_bytes, 5002);
    assert_eq!(beta.file_count, 2);
    assert_eq!(beta.git, GitState::NoGit);
    assert_eq!(beta.root, fs::canonicalize(&root).unwrap());

    let alpha = result.projects.iter().find(|p| p.name == "alpha").unwrap();
    assert_eq!(alpha.size_bytes, 1001);
    assert_eq!(alpha.file_count, 2);

    let myrepo = result.projects.iter().find(|p| p.name == "myrepo").unwrap();
    assert!(matches!(myrepo.git, GitState::NoRemote { .. }));
    assert!(myrepo.size_bytes >= 3);

    let sum: u64 = result.projects.iter().map(|p| p.size_bytes).sum();
    assert_eq!(result.total_bytes, sum);
    let files: u64 = result.projects.iter().map(|p| p.file_count).sum();
    assert_eq!(result.total_files, files);
}

#[test]
fn respects_max_depth() {
    let temp = TempDir::new("depth");
    let root = temp.path.join("root");
    fs::create_dir_all(root.join("nested/beta")).unwrap();
    fs::write(root.join("nested/beta/package.json"), "{}").unwrap();
    fs::create_dir_all(root.join("alpha")).unwrap();
    fs::write(root.join("alpha/Cargo.toml"), "x").unwrap();

    let shallow = scanner::scan(std::slice::from_ref(&root), 1);
    let names: Vec<&str> = shallow.projects.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["alpha"]);

    let deep = scanner::scan(&[root], 4);
    let names: Vec<&str> = deep.projects.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"nested/beta"));
    assert!(names.contains(&"alpha"));
}

#[test]
fn modified_time_ignores_git_and_artifacts() {
    let temp = TempDir::new("mtime");
    let root = temp.path.join("root");
    let repo = root.join("repo");
    init_repo(&repo);
    commit_file(&repo, "a.txt", "a", "init");
    let file_mtime = fs::metadata(repo.join("a.txt"))
        .unwrap()
        .modified()
        .unwrap();

    thread::sleep(Duration::from_millis(20));
    fs::create_dir_all(repo.join("node_modules")).unwrap();
    fs::write(repo.join("node_modules/new.txt"), "new").unwrap();
    fs::create_dir_all(repo.join("target")).unwrap();
    fs::write(repo.join("target/new.txt"), "new").unwrap();
    fs::write(repo.join(".git/recent-file"), "new").unwrap();

    let result = scanner::scan(std::slice::from_ref(&root), 4);
    assert_eq!(result.projects.len(), 1);
    let project = &result.projects[0];
    assert_eq!(
        project.modified,
        Some(file_mtime),
        "mtime of .git/node_modules/target must not count as an update"
    );
}

#[test]
fn root_itself_as_project() {
    let temp = TempDir::new("rootproj");
    let repo = temp.path.join("myproject");
    init_repo(&repo);
    commit_file(&repo, "Cargo.toml", "[package]\nname=\"x\"\n", "init");

    let result = scanner::scan(std::slice::from_ref(&repo), 4);
    assert_eq!(result.projects.len(), 1);
    assert_eq!(result.projects[0].name, "myproject");
    assert_eq!(result.projects[0].path, fs::canonicalize(&repo).unwrap());
}
