def a(job)
  x = [job.name, job.tap { |j| j.done = true }]
end
