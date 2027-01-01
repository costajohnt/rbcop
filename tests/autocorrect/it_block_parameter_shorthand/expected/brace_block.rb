foo.each {  { post: it } }
foo.each {  bar(post: it, x: 1) }
foo.each {  bar(post: it) }
foo.each { |post| bar(:post, posts) }
