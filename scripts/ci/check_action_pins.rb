#!/usr/bin/env ruby
# frozen_string_literal: true

# Every external action must be pinned to a full commit SHA followed by a
# `# vX.Y.Z` comment (which Dependabot keeps in step with the SHA), and every
# container image to a sha256 digest.

require "yaml"

ROOT = File.expand_path("../..", __dir__)
PINNED_ACTION = %r{\A[\w.-]+/[\w.-]+(?:/[\w.-]+)*@[0-9a-f]{40}\z}
PINNED_IMAGE = /\A\S+@sha256:[0-9a-f]{64}\z/
VERSION_COMMENT = /\Av\d+(?:\.\d+)*\z/
USES_LINE = /\A\s*(?:-\s+)?uses:\s*[^\s#]+\s*(?:#\s*(?<version>\S+))?\s*\z/

def collect(node, key, found = [])
  case node
  when Hash
    node.each do |name, value|
      found << value if name == key
      collect(value, key, found)
    end
  when Array
    node.each { |item| collect(item, key, found) }
  end
  found
end

errors = []
workflows = Dir[File.join(ROOT, ".github/workflows/*.{yml,yaml}")].sort
errors << "no workflows found" if workflows.empty?

workflows.each do |path|
  name = path.delete_prefix("#{ROOT}/")
  source = File.read(path, encoding: "UTF-8")
  document = YAML.safe_load(source, aliases: false)

  lines = source.lines
  YAML.parse(source).each do |node|
    next unless node.mapping?

    node.children.each_slice(2) do |key, value|
      next unless key.scalar? && key.value == "uses"

      location = "#{name}:#{key.start_line + 1}"
      line = lines.fetch(key.start_line).chomp
      match = USES_LINE.match(line)
      unless match && value.scalar? && value.end_line == key.start_line
        errors << "#{location}: expected a single block-style `uses:` line: #{line.strip}"
        next
      end

      ref = value.value
      next if ref.start_with?("./")

      if ref.start_with?("docker://")
        unless PINNED_IMAGE.match?(ref.delete_prefix("docker://"))
          errors << "#{location}: docker action is not pinned to a digest: #{ref}"
        end
      elsif !PINNED_ACTION.match?(ref)
        errors << "#{location}: action is not pinned to a full commit SHA: #{line.strip}"
      elsif !VERSION_COMMENT.match?(match[:version].to_s)
        errors << "#{location}: pinned action needs a `# vX.Y.Z` comment: #{line.strip}"
      end
    end
  end

  jobs = document.fetch("jobs", {})
  images = collect(jobs.values.map { |job| job.slice("container", "services") }, "image")
  images += jobs.values.map { |job| job["container"] }.grep(String)
  images.each do |image|
    errors << "#{name}: container image is not pinned to a digest: #{image}" unless PINNED_IMAGE.match?(image.to_s)
  end
end

if errors.empty?
  puts "action pins: #{workflows.length} workflows verified"
else
  warn errors
  exit 1
end
