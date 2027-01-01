def one
  return (x == 1)
end

def no_space
  return(x.y?)
end

def nested
  return ((x == 1))
end

def none?
  return ()
end

def several?
  return (x; y?)
end

def first_of_two
  return (x == 1), 1
end

def second_of_two?
  return 1, (x == 1)
end

def early
  return (x == 1) if z

  true
end

def not_boolean
  return (x)
end
