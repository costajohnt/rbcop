def a(job)
  x = job, job&.tap { |j| j&.done = true }
end
