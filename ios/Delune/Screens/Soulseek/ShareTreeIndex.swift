import Foundation

/// Someone's shares as a tree of folders, built from the flat list the server sends, and the rows
/// to draw for what's open (or what a filter finds).
struct ShareNode: Identifiable, Equatable, Sendable {
    /// Full path, `\`-separated.
    var path: String
    var name: String
    var depth: Int
    /// Set when this path is itself a shared folder with files.
    var folder: ShareFolder?
    var children: [ShareNode]
    /// Shared folders at or below this node.
    var count: Int
    var id: String { path }

    var isAlbum: Bool { (folder?.audioFiles ?? 0) > 0 }
    var isExpandable: Bool { !children.isEmpty }
}

enum ShareTreeIndex {
    static func build(_ folders: [ShareFolder]) -> [ShareNode] {
        final class Builder {
            var path: String
            var name: String
            var depth: Int
            var folder: ShareFolder?
            var children: [Builder] = []
            var index: [String: Builder] = [:]
            init(path: String, name: String, depth: Int) {
                self.path = path
                self.name = name
                self.depth = depth
            }

            func finish() -> ShareNode {
                let kids = children
                    .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
                    .map { $0.finish() }
                let count = (folder == nil ? 0 : 1) + kids.reduce(0) { $0 + $1.count }
                return ShareNode(path: path, name: name, depth: depth, folder: folder, children: kids, count: count)
            }
        }

        let root = Builder(path: "", name: "", depth: -1)
        for folder in folders {
            var parent = root
            var path = ""
            for (depth, segment) in SoulseekPath.segments(folder.path).enumerated() {
                path = path.isEmpty ? segment : path + "\\" + segment
                if let existing = parent.index[segment] {
                    parent = existing
                } else {
                    let node = Builder(path: path, name: segment, depth: depth)
                    parent.index[segment] = node
                    parent.children.append(node)
                    parent = node
                }
            }
            if parent !== root { parent.folder = folder }
        }
        return root.finish().children
    }

    /// What opens first: follow single-child chains so the first screen has something to pick.
    static func initiallyOpen(_ nodes: [ShareNode]) -> Set<String> {
        var open = Set<String>()
        var level = nodes
        while level.count == 1, !level[0].children.isEmpty {
            open.insert(level[0].path)
            level = level[0].children
        }
        return open
    }

    /// Nodes whose ancestors are all open; with a filter, every branch leading to a match, opened.
    static func visibleRows(_ nodes: [ShareNode], open: Set<String>, filter: String) -> [ShareNode] {
        let needle = filter.trimmingCharacters(in: .whitespaces).lowercased()
        var keep: Set<String>?
        if !needle.isEmpty {
            var matched = Set<String>()
            func mark(_ level: [ShareNode]) {
                for node in level {
                    if node.path.lowercased().contains(needle) {
                        let segments = node.path.components(separatedBy: "\\")
                        for i in 1...segments.count { matched.insert(segments.prefix(i).joined(separator: "\\")) }
                    }
                    mark(node.children)
                }
            }
            mark(nodes)
            keep = matched
        }
        var rows: [ShareNode] = []
        func walk(_ level: [ShareNode]) {
            for node in level {
                if let keep, !keep.contains(node.path) { continue }
                rows.append(node)
                if keep != nil || open.contains(node.path) { walk(node.children) }
            }
        }
        walk(nodes)
        return rows
    }
}
